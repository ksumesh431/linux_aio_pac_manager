import { Form, router } from '@inertiajs/react';
import { useEffect, useMemo, useRef } from 'react';

import { formatBytes } from '../lib/format';
import { requestKey } from '../lib/request';
import Pager from './Pager';

interface FlatpakOfferRow {
    sourceKey: string;
    sourceRevision: number;
    sourceLabel: string;
    remote: string;
    reference: string;
    name: string;
    arch: string;
    branch: string;
    downloadBytes: number;
    installedBytes: number;
}

interface FlatpakSourceStatus {
    sourceKey: string;
    sourceLabel: string;
    remote: string;
    errorCode: string | null;
    stale: boolean;
    refreshing: boolean;
    offerCount: number;
}

export interface FlatpakPage {
    offers: FlatpakOfferRow[];
    sources: FlatpakSourceStatus[];
    total: number;
    page: number;
    perPage: number;
    hasNext: boolean;
}

interface Props {
    flatpak: FlatpakPage;
    preview: boolean;
    onPage: (page: number) => void;
}

const FIRST_POLL_MS = 500;
const SLOWEST_POLL_MS = 5000;

/** Pick up a list that is being fetched in the background, asking less often as it takes longer. */
function useBackgroundRefresh(flatpak: FlatpakPage) {
    const delay = useRef(FIRST_POLL_MS);
    useEffect(() => {
        if (!flatpak.sources.some((source) => source.refreshing)) {
            delay.current = FIRST_POLL_MS;
            return;
        }
        const timer = window.setTimeout(() => {
            delay.current = Math.min(delay.current * 2, SLOWEST_POLL_MS);
            router.reload({ only: ['flatpak', 'sourceFilters'] });
        }, delay.current);
        return () => window.clearTimeout(timer);
    }, [flatpak]);
}

export default function FlatpakOffers({ flatpak, preview, onPage }: Props) {
    useBackgroundRefresh(flatpak);
    const failed = flatpak.sources.filter((source) => source.errorCode);
    const loading = flatpak.sources.some((source) => source.refreshing && source.offerCount === 0);
    const references = flatpak.offers.map((offer) => `${offer.sourceKey} ${offer.reference}`);
    const keys = useMemo(
        () => Object.fromEntries(references.map((reference) => [reference, requestKey()])),
        [references.join('\n')],
    );

    return (
        <>
            {failed.length > 0 && (
                <div
                    role="status"
                    className="mb-6 rounded-lg border border-[#e3b4a8] bg-[#fff8f5] p-4 text-sm text-[#7a2e1f] dark:border-[#5a2f27] dark:bg-[#1d100d] dark:text-[#f0b9a9]"
                >
                    <p className="font-medium">A Flatpak repository is unavailable</p>
                    <ul className="mt-1 list-inside list-disc text-xs">
                        {failed.map((source) => (
                            <li key={source.sourceKey}>
                                {source.sourceLabel} ({source.remote}): {source.errorCode}
                                {source.stale && ' · showing the last cached offers'}
                            </li>
                        ))}
                    </ul>
                </div>
            )}

            {loading && (
                <p role="status" className="mb-6 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                    Loading Flatpak applications…
                </p>
            )}

            {flatpak.total > 0 && (
                <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                    <h2 className="text-base font-medium">Flatpak applications</h2>
                    <p className="mt-1 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                        {flatpak.total} {flatpak.total === 1 ? 'application' : 'applications'} from your signed user
                        Flatpak remotes. Runtime-only results are hidden.
                    </p>
                    <ul className="mt-4 divide-y divide-[#e3e3e0] dark:divide-[#2a2a27]">
                        {flatpak.offers.map((offer, position) => (
                            <li key={references[position]} className="py-3">
                                <div className="flex items-start justify-between gap-4">
                                    <div className="min-w-0">
                                        <p className="truncate text-sm font-medium">{offer.name}</p>
                                        <p className="mt-0.5 text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                            {offer.branch} · {offer.arch} · {offer.sourceLabel}
                                        </p>
                                        <p className="mt-1 break-all font-mono text-[11px] text-[#706f6c] dark:text-[#a1a09a]">
                                            {offer.reference} · {formatBytes(offer.downloadBytes)} download ·{' '}
                                            {formatBytes(offer.installedBytes)} installed
                                        </p>
                                    </div>
                                    {!preview && (
                                        <Form action="/flatpak-install-plans" method="post" className="shrink-0">
                                            {({ processing }) => (
                                                <>
                                                    <input
                                                        type="hidden"
                                                        name="request_key"
                                                        value={keys[references[position]]}
                                                    />
                                                    <input type="hidden" name="source_key" value={offer.sourceKey} />
                                                    <input
                                                        type="hidden"
                                                        name="source_revision"
                                                        value={offer.sourceRevision}
                                                    />
                                                    <input type="hidden" name="remote" value={offer.remote} />
                                                    <input type="hidden" name="reference" value={offer.reference} />
                                                    <button
                                                        type="submit"
                                                        disabled={processing}
                                                        className="rounded-md bg-[#1b1b18] px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50 dark:bg-[#ededec] dark:text-[#111110]"
                                                    >
                                                        Install…
                                                    </button>
                                                </>
                                            )}
                                        </Form>
                                    )}
                                </div>
                            </li>
                        ))}
                    </ul>
                    <Pager
                        label="Flatpak pages"
                        page={flatpak.page}
                        perPage={flatpak.perPage}
                        hasNext={flatpak.hasNext}
                        onPage={onPage}
                    />
                </section>
            )}
        </>
    );
}
