import { Form, Head, Link, usePage } from '@inertiajs/react';
import { type ReactNode, useEffect, useMemo, useState } from 'react';

import ManagerLayout from '../../layouts/ManagerLayout';
import { requestKey } from '../../lib/request';
import type { SharedProps } from '../../types/manager';

interface OfferRow {
    offerKey: string;
    appKey: string;
    name: string;
    summary: string | null;
    provider: string;
    version: string;
    arch: string;
    channel: string;
    sourceKey: string;
    sourceLabel: string;
    sourceRevision: number;
    generation: string;
    downloadBytes: number | null;
    iconUrl: string | null;
}

interface FlatpakOfferRow {
    sourceKey: string;
    sourceRevision: number;
    sourceLabel: string;
    remote: string;
    reference: string;
    name: string;
    arch: string;
    branch: string;
    commit: string;
    downloadBytes: number;
    installedBytes: number;
    stale: boolean;
}

interface FlatpakSourceStatus {
    sourceKey: string;
    sourceLabel: string;
    remote: string;
    errorCode: string | null;
    stale: boolean;
}

interface Props extends SharedProps {
    offers: OfferRow[];
    flatpakOffers: FlatpakOfferRow[];
    flatpakStatus: FlatpakSourceStatus[];
    catalogRevision: number;
}

function formatBytes(bytes: number | null) {
    if (bytes === null) return '';
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KiB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
}

function Catalog({ offers, flatpakOffers, flatpakStatus, catalogRevision }: Props) {
    const { props } = usePage<SharedProps>();
    const preview = props.manager?.mode === 'preview';
    const [dragging, setDragging] = useState(false);
    const keys = useMemo(
        () => Object.fromEntries(offers.map((offer) => [offer.offerKey, requestKey()])),
        [catalogRevision],
    );
    const flatpakKeys = useMemo(
        () => Object.fromEntries(flatpakOffers.map((offer) => [offer.reference, requestKey()])),
        [catalogRevision, flatpakOffers],
    );

    useEffect(() => {
        const enter = () => setDragging(true);
        const leave = () => setDragging(false);
        window.addEventListener('aio:drag-enter', enter);
        window.addEventListener('aio:drag-leave', leave);
        return () => {
            window.removeEventListener('aio:drag-enter', enter);
            window.removeEventListener('aio:drag-leave', leave);
        };
    }, []);

    return (
        <>
            <Head title="Applications" />

            {dragging && (
                <div className="pointer-events-none fixed inset-0 z-50 flex items-center justify-center bg-[#0b0b0a]/70 p-8">
                    <div className="rounded-2xl border-2 border-dashed border-white/60 px-12 py-10 text-center text-white">
                        <p className="text-lg font-medium">Drop to inspect</p>
                        <p className="mt-1 text-sm text-white/70">Nothing installs until you review it.</p>
                    </div>
                </div>
            )}

            <div className="mx-auto max-w-4xl px-6 py-10 lg:px-10">
                <header className="mb-8">
                    <h1 className="text-2xl font-semibold tracking-tight">Applications</h1>
                    <p className="mt-2 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                        Install and remove applications from one place.
                    </p>
                </header>

                {preview && (
                    <div
                        role="status"
                        className="mb-6 rounded-lg border border-[#e3e3e0] bg-white p-4 text-sm text-[#4b4b47] dark:border-[#2a2a27] dark:bg-[#161615] dark:text-[#c9c8c2]"
                    >
                        Preview mode. Installation is only available in the desktop app.
                    </div>
                )}

                {!preview && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Add a package</h2>
                        <p className="mt-1 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            Drop a package anywhere in this window, or choose a file. It is copied to private staging
                            and inspected; nothing installs yet.
                        </p>
                        <div className="mt-4 flex flex-wrap gap-2">
                            <Form action="/file-selections" method="post">
                                {({ processing }) => (
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="rounded-md bg-[#1b1b18] px-4 py-2 text-sm font-medium text-white disabled:opacity-50 dark:bg-[#ededec] dark:text-[#111110]"
                                    >
                                        Open package…
                                    </button>
                                )}
                            </Form>
                            <Link
                                href="/repositories"
                                className="rounded-md border border-[#1b1b18]/15 px-4 py-2 text-sm font-medium dark:border-white/20"
                            >
                                Manage repositories
                            </Link>
                        </div>
                    </section>
                )}

                {flatpakStatus.filter((status) => status.errorCode).length > 0 && (
                    <div
                        role="status"
                        className="mb-6 rounded-lg border border-[#e3b4a8] bg-[#fff8f5] p-4 text-sm text-[#7a2e1f] dark:border-[#5a2f27] dark:bg-[#1d100d] dark:text-[#f0b9a9]"
                    >
                        <p className="font-medium">A Flatpak repository is unavailable</p>
                        <ul className="mt-1 list-inside list-disc text-xs">
                            {flatpakStatus
                                .filter((status) => status.errorCode)
                                .map((status) => (
                                    <li key={status.sourceKey}>
                                        {status.sourceLabel} ({status.remote}): {status.errorCode}
                                        {status.stale && ' · showing the last cached offers'}
                                    </li>
                                ))}
                        </ul>
                    </div>
                )}

                {flatpakOffers.length > 0 && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Flatpak applications</h2>
                        <p className="mt-1 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            Offers resolved from your signed user Flatpak remotes. Runtime-only results are hidden.
                        </p>
                        <ul className="mt-4 divide-y divide-[#e3e3e0] dark:divide-[#2a2a27]">
                            {flatpakOffers.map((offer) => (
                                <li key={`${offer.remote}-${offer.reference}`} className="py-3">
                                    <div className="flex items-start justify-between gap-4">
                                        <div className="min-w-0">
                                            <p className="truncate text-sm font-medium">{offer.name}</p>
                                            <p className="mt-0.5 text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                                {offer.branch} · {offer.arch} · {offer.sourceLabel}
                                            </p>
                                            <p className="mt-1 break-all font-mono text-[11px] text-[#706f6c] dark:text-[#a1a09a]">
                                                {offer.reference} · {formatBytes(offer.downloadBytes)} download ·{' '}
                                                {formatBytes(offer.installedBytes)} installed
                                                {offer.stale && ' · cached'}
                                            </p>
                                        </div>
                                        {!preview && (
                                            <Form action="/flatpak-install-plans" method="post" className="shrink-0">
                                                {({ processing }) => (
                                                    <>
                                                        <input
                                                            type="hidden"
                                                            name="request_key"
                                                            value={flatpakKeys[offer.reference]}
                                                        />
                                                        <input
                                                            type="hidden"
                                                            name="source_key"
                                                            value={offer.sourceKey}
                                                        />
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
                    </section>
                )}

                {offers.length === 0 ? (
                    <section className="rounded-xl border border-dashed border-[#d8d7d2] px-6 py-12 text-center dark:border-[#33332f]">
                        <h2 className="text-base font-medium">
                            {flatpakOffers.length > 0
                                ? 'No portable applications published'
                                : 'No applications published'}
                        </h2>
                        <p className="mx-auto mt-2 max-w-sm text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            Add a signed portable source, then refresh it to publish applications.
                        </p>
                    </section>
                ) : (
                    <ul className="divide-y divide-[#e3e3e0] overflow-hidden rounded-xl border border-[#e3e3e0] dark:divide-[#2a2a27] dark:border-[#2a2a27]">
                        {offers.map((offer) => (
                            <li key={offer.offerKey} className="bg-white/60 px-5 py-4 dark:bg-[#161615]">
                                <div className="flex items-start justify-between gap-4">
                                    <div className="min-w-0">
                                        <p className="truncate text-sm font-medium">{offer.name}</p>
                                        <p className="mt-0.5 text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                            {offer.version} · {offer.provider} · {offer.arch} · {offer.sourceLabel}
                                        </p>
                                        {offer.summary && (
                                            <p className="mt-1 text-sm text-[#4b4b47] dark:text-[#c9c8c2]">
                                                {offer.summary}
                                            </p>
                                        )}
                                        <p className="mt-1 font-mono text-[11px] text-[#706f6c] dark:text-[#a1a09a]">
                                            {formatBytes(offer.downloadBytes)} · catalog {catalogRevision}
                                        </p>
                                    </div>
                                    {!preview && (
                                        <Form action="/install-plans" method="post" className="shrink-0">
                                            {({ processing }) => (
                                                <>
                                                    <input
                                                        type="hidden"
                                                        name="request_key"
                                                        value={keys[offer.offerKey]}
                                                    />
                                                    <input type="hidden" name="offer_key" value={offer.offerKey} />
                                                    <input type="hidden" name="generation" value={offer.generation} />
                                                    <input
                                                        type="hidden"
                                                        name="source_revision"
                                                        value={offer.sourceRevision}
                                                    />
                                                    <input type="hidden" name="app_key" value={offer.appKey} />
                                                    <input type="hidden" name="policy" value="exact" />
                                                    <button
                                                        type="submit"
                                                        disabled={processing}
                                                        className="rounded-md bg-[#1b1b18] px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50 dark:bg-[#ededec] dark:text-[#111110]"
                                                    >
                                                        Install from {offer.sourceLabel}
                                                    </button>
                                                </>
                                            )}
                                        </Form>
                                    )}
                                </div>
                            </li>
                        ))}
                    </ul>
                )}
            </div>
        </>
    );
}

export default Object.assign(Catalog, {
    layout: (page: ReactNode) => <ManagerLayout>{page}</ManagerLayout>,
});
