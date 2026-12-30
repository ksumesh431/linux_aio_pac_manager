import { Form, Head, Link, router, usePage } from '@inertiajs/react';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';

import AppIcon from '../../components/AppIcon';
import FlatpakOffers, { type FlatpakPage } from '../../components/FlatpakOffers';
import Pager from '../../components/Pager';
import SearchBox from '../../components/SearchBox';
import ManagerLayout from '../../layouts/ManagerLayout';
import { type CatalogFilters, catalogParams } from '../../lib/catalog';
import { formatBytes } from '../../lib/format';
import { requestKey } from '../../lib/request';
import type { SharedProps } from '../../types/manager';

interface InstalledRef {
    installationKey: string;
    version: string;
    provider: string;
    revision: number;
}

interface CatalogOffer {
    offerKey: string;
    generation: string;
    sourceKey: string;
    sourceRevision: number;
    sourceLabel: string;
    provider: string;
    profile: string;
    version: string;
    arch: string;
    channel: string;
    downloadBytes: number | null;
    trust: string;
    canInstall: boolean;
    reasonCode: string | null;
}

interface CatalogGroup {
    appKey: string;
    name: string;
    summary: string | null;
    iconUrl: string | null;
    offerCount: number;
    sourceCount: number;
    installed: InstalledRef[];
    canAutoInstall: boolean;
    offers: CatalogOffer[] | null;
}

interface SourceFilter {
    sourceKey: string;
    label: string;
    kind: string;
    profile: string;
    enabled: boolean;
    reasonCode: string | null;
    offerCount: number;
}

interface Props extends SharedProps {
    groups: CatalogGroup[];
    filters: CatalogFilters;
    sourceFilters: SourceFilter[];
    catalogRevision: number;
    total: number;
    page: number;
    perPage: number;
    hasNext: boolean;
    notice: string | null;
    flatpak: FlatpakPage;
}

type DragOffer = CatalogOffer & { app_key: string };

function Catalog({
    groups,
    filters,
    sourceFilters,
    catalogRevision,
    total,
    page,
    perPage,
    hasNext,
    notice,
    flatpak,
}: Props) {
    const { props } = usePage<SharedProps>();
    const preview = props.manager?.mode === 'preview';
    const [draggingOffer, setDraggingOffer] = useState<DragOffer | null>(null);
    const resultsRef = useRef<HTMLElement>(null);
    const keys = useMemo(
        () =>
            Object.fromEntries(
                groups.flatMap((group) => group.offers ?? []).map((offer) => [offer.offerKey, requestKey()]),
            ),
        [catalogRevision, filters.showSources, groups],
    );
    const autoKeys = useMemo(
        () =>
            Object.fromEntries(
                groups.filter((group) => group.canAutoInstall).map((group) => [group.appKey, requestKey()]),
            ),
        [catalogRevision, groups],
    );
    useEffect(() => {
        const dragOver = (event: DragEvent) => {
            if (event.dataTransfer?.types.includes('application/x-aio-offer')) {
                event.preventDefault();
            }
        };
        const drop = (event: DragEvent) => {
            const raw = event.dataTransfer?.getData('application/x-aio-offer');
            if (!raw) return;
            event.preventDefault();
            try {
                const offer = JSON.parse(raw) as DragOffer;
                setDraggingOffer(null);
                router.post('/install-plans', {
                    request_key: requestKey(),
                    offer_key: offer.offerKey,
                    generation: offer.generation,
                    source_revision: String(offer.sourceRevision),
                    app_key: offer.app_key,
                    policy: 'exact',
                });
            } catch {
                // Ignore a foreign or malformed in-app drag payload.
            }
        };
        window.addEventListener('dragover', dragOver);
        window.addEventListener('drop', drop);
        return () => {
            window.removeEventListener('dragover', dragOver);
            window.removeEventListener('drop', drop);
        };
    }, []);

    const navigate = (overrides: Record<string, string>) => {
        router.get('/', catalogParams(filters, catalogRevision, page, overrides), {
            preserveScroll: true,
            preserveState: true,
        });
    };

    return (
        <>
            <Head title="Applications" />

            {draggingOffer && (
                <div className="pointer-events-none fixed inset-0 z-50 flex items-center justify-center bg-[#0b0b0a]/70 p-8">
                    <div className="rounded-2xl border-2 border-dashed border-white/60 px-12 py-10 text-center text-white">
                        <p className="text-lg font-medium">Drop to install from {draggingOffer.sourceLabel}</p>
                        <p className="mt-1 text-sm text-white/70">Nothing installs until you review it.</p>
                    </div>
                </div>
            )}

            <div className="mx-auto max-w-4xl px-6 py-10 lg:px-10">
                <header className="mb-8">
                    <h1 className="text-2xl font-semibold tracking-tight">Applications</h1>
                    <p className="mt-2 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                        Install and remove applications from one place. Every source is explicit.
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

                <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                    <SearchBox
                        query={filters.q}
                        sourceKey={filters.sourceKey}
                        showSources={filters.showSources}
                        catalogRevision={catalogRevision}
                        onBusyChange={(busy) => {
                            const results = resultsRef.current;
                            if (results) {
                                results.ariaBusy = String(busy);
                                results.dataset.searching = String(busy);
                            }
                        }}
                    />
                    <div className="mt-4 flex flex-wrap items-center gap-2">
                        <button
                            type="button"
                            onClick={() => navigate({ source_key: '', page: '1' })}
                            className={`rounded-full border px-3 py-1 text-xs font-medium ${
                                filters.sourceKey === null
                                    ? 'border-[#1b1b18] bg-[#1b1b18] text-white dark:border-[#ededec] dark:bg-[#ededec] dark:text-[#111110]'
                                    : 'border-[#d8d7d2] text-[#4b4b47] dark:border-[#33332f] dark:text-[#c9c8c2]'
                            }`}
                        >
                            All sources
                        </button>
                        {sourceFilters.map((source) => (
                            <button
                                key={source.sourceKey}
                                type="button"
                                disabled={!source.enabled}
                                title={source.reasonCode ?? undefined}
                                onClick={() =>
                                    navigate({
                                        source_key: filters.sourceKey === source.sourceKey ? '' : source.sourceKey,
                                        page: '1',
                                    })
                                }
                                className={`rounded-full border px-3 py-1 text-xs font-medium ${
                                    !source.enabled
                                        ? 'border-dashed border-[#d8d7d2] text-[#706f6c] dark:border-[#33332f] dark:text-[#a1a09a]'
                                        : filters.sourceKey === source.sourceKey
                                          ? 'border-[#1b1b18] bg-[#1b1b18] text-white dark:border-[#ededec] dark:bg-[#ededec] dark:text-[#111110]'
                                          : 'border-[#d8d7d2] text-[#4b4b47] dark:border-[#33332f] dark:text-[#c9c8c2]'
                                }`}
                            >
                                {source.label} ·{' '}
                                {source.enabled
                                    ? source.offerCount
                                    : source.reasonCode === 'source_disabled'
                                      ? 'disabled'
                                      : 'unavailable'}
                            </button>
                        ))}
                        <button
                            type="button"
                            onClick={() => navigate({ show_sources: filters.showSources ? '' : '1', page: '1' })}
                            aria-expanded={filters.showSources}
                            className="rounded-full border border-[#d8d7d2] px-3 py-1 text-xs font-medium text-[#4b4b47] dark:border-[#33332f] dark:text-[#c9c8c2]"
                        >
                            {filters.showSources ? 'Hide sources' : 'Show sources'}
                        </button>
                        <span className="text-xs text-[#706f6c] dark:text-[#a1a09a]">
                            {total + flatpak.total} {total + flatpak.total === 1 ? 'application' : 'applications'} ·
                            catalog {catalogRevision}
                        </span>
                    </div>
                </section>

                {notice && (
                    <div
                        role="status"
                        className="mb-6 rounded-lg border border-[#e3d2a8] bg-[#fff9ec] p-4 text-sm text-[#6f551f] dark:border-[#5a4a27] dark:bg-[#1d180d] dark:text-[#e7cf8b]"
                    >
                        {notice}
                    </div>
                )}

                <FlatpakOffers
                    flatpak={flatpak}
                    preview={preview}
                    onPage={(next) => navigate({ flatpak_page: String(next) })}
                />

                <section
                    ref={resultsRef}
                    aria-label="Catalog results"
                    aria-busy={false}
                    data-catalog-results
                    data-filter-query={filters.q ?? ''}
                    data-source-key={filters.sourceKey ?? ''}
                    data-page-number={page}
                    data-searching="false"
                    data-result-count={total}
                >
                    {groups.length === 0 && flatpak.total > 0 ? null : groups.length === 0 ? (
                        <section className="rounded-xl border border-dashed border-[#d8d7d2] px-6 py-12 text-center dark:border-[#33332f]">
                            <h2 className="text-base font-medium">
                                {filters.q
                                    ? 'No matching applications'
                                    : filters.sourceKey
                                      ? 'No applications in this source'
                                      : sourceFilters.some((source) => source.enabled)
                                        ? 'No applications published'
                                        : sourceFilters.length > 0
                                          ? 'No sources enabled'
                                          : 'No applications published'}
                            </h2>
                            <p className="mx-auto mt-2 max-w-sm text-sm text-[#706f6c] dark:text-[#a1a09a]">
                                {filters.q
                                    ? 'Clear the search or change the source filter.'
                                    : filters.sourceKey
                                      ? 'Clear the source filter or enable the source in Repositories.'
                                      : sourceFilters.length > 0
                                        ? 'Enable a source in Repositories, then refresh it to publish applications.'
                                        : 'Add a signed source, then refresh it to publish applications.'}
                            </p>
                            {filters.q && (
                                <button
                                    type="button"
                                    onClick={() => navigate({ q: '', page: '1' })}
                                    className="mt-4 rounded-md border border-[#1b1b18]/15 px-4 py-2 text-sm font-medium dark:border-white/20"
                                >
                                    Clear search
                                </button>
                            )}
                            {!filters.q && filters.sourceKey && (
                                <button
                                    type="button"
                                    onClick={() => navigate({ source_key: '', page: '1' })}
                                    className="mt-4 rounded-md border border-[#1b1b18]/15 px-4 py-2 text-sm font-medium dark:border-white/20"
                                >
                                    All sources
                                </button>
                            )}
                        </section>
                    ) : (
                        <ul className="divide-y divide-[#e3e3e0] overflow-hidden rounded-xl border border-[#e3e3e0] dark:divide-[#2a2a27] dark:border-[#2a2a27]">
                            {groups.map((group) => (
                                <li
                                    key={group.appKey}
                                    data-catalog-group
                                    data-app-key={group.appKey}
                                    data-app-name={group.name}
                                    className="bg-white/60 px-5 py-4 [contain-intrinsic-block-size:auto_7rem] [content-visibility:auto] dark:bg-[#161615]"
                                >
                                    <div className="flex items-start justify-between gap-4">
                                        <div className="flex min-w-0 items-start gap-3">
                                            <AppIcon name={group.name} iconUrl={group.iconUrl} />
                                            <div className="min-w-0">
                                                <p className="truncate text-sm font-medium">{group.name}</p>
                                                {group.summary && (
                                                    <p className="mt-1 text-sm text-[#4b4b47] dark:text-[#c9c8c2]">
                                                        {group.summary}
                                                    </p>
                                                )}
                                                <p className="mt-1 text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                                    {group.sourceCount} {group.sourceCount === 1 ? 'source' : 'sources'}{' '}
                                                    · {group.offerCount} {group.offerCount === 1 ? 'offer' : 'offers'}
                                                    {group.installed.length > 0 &&
                                                        ` · installed ${group.installed[0].version}`}
                                                </p>
                                                {group.installed.length > 0 && (
                                                    <Link
                                                        href="/installed"
                                                        className="mt-2 inline-block text-xs font-medium text-[#1d4ed8] hover:underline dark:text-[#9bbcff]"
                                                    >
                                                        Open installed copy
                                                    </Link>
                                                )}
                                            </div>
                                        </div>
                                        <div className="flex shrink-0 flex-wrap items-center justify-end gap-2">
                                            {!preview && group.canAutoInstall && (
                                                <Form action="/install-plans" method="post">
                                                    {({ processing }) => (
                                                        <>
                                                            <input
                                                                type="hidden"
                                                                name="request_key"
                                                                value={autoKeys[group.appKey]}
                                                            />
                                                            <input type="hidden" name="app_key" value={group.appKey} />
                                                            <input type="hidden" name="policy" value="auto" />
                                                            <input
                                                                type="hidden"
                                                                name="catalog_revision"
                                                                value={catalogRevision}
                                                            />
                                                            <button
                                                                type="submit"
                                                                disabled={processing}
                                                                aria-busy={processing}
                                                                className="rounded-md bg-[#1b1b18] px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50 dark:bg-[#ededec] dark:text-[#111110]"
                                                            >
                                                                {processing
                                                                    ? 'Comparing available sources…'
                                                                    : 'Install'}
                                                            </button>
                                                        </>
                                                    )}
                                                </Form>
                                            )}
                                            <span className="rounded-full bg-[#f3f2ee] px-2.5 py-1 text-xs font-medium text-[#4b4b47] dark:bg-[#222220] dark:text-[#c9c8c2]">
                                                {group.canAutoInstall ? 'auto eligible' : 'manual'}
                                            </span>
                                        </div>
                                    </div>

                                    {group.offers ? (
                                        <ul className="mt-3 divide-y divide-[#e3e3e0] border-t border-[#e3e3e0] dark:divide-[#2a2a27] dark:border-[#2a2a27]">
                                            {group.offers.map((offer) => (
                                                <li
                                                    key={offer.offerKey}
                                                    draggable={!preview && offer.canInstall}
                                                    onDragStart={(event) => {
                                                        const payload: DragOffer = { ...offer, app_key: group.appKey };
                                                        event.dataTransfer.effectAllowed = 'copy';
                                                        event.dataTransfer.setData(
                                                            'application/x-aio-offer',
                                                            JSON.stringify(payload),
                                                        );
                                                        setDraggingOffer(payload);
                                                    }}
                                                    onDragEnd={() => setDraggingOffer(null)}
                                                    className="py-3"
                                                >
                                                    <div className="flex flex-wrap items-start justify-between gap-3">
                                                        <div className="min-w-0">
                                                            <p className="text-sm font-medium">
                                                                {offer.sourceLabel} · {offer.version}
                                                            </p>
                                                            <p className="mt-0.5 text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                                                {offer.provider}/{offer.profile} · {offer.arch} ·{' '}
                                                                {offer.channel} · {offer.trust}
                                                            </p>
                                                            <p className="mt-1 break-all font-mono text-[11px] text-[#706f6c] dark:text-[#a1a09a]">
                                                                {formatBytes(offer.downloadBytes)} · {offer.offerKey}
                                                            </p>
                                                            {offer.reasonCode && (
                                                                <p className="mt-1 text-xs text-[#7a2e1f] dark:text-[#f0b9a9]">
                                                                    {offer.reasonCode.replaceAll('_', ' ')}
                                                                </p>
                                                            )}
                                                        </div>
                                                        {!preview && offer.canInstall && (
                                                            <Form
                                                                action="/install-plans"
                                                                method="post"
                                                                className="shrink-0"
                                                            >
                                                                {({ processing }) => (
                                                                    <>
                                                                        <input
                                                                            type="hidden"
                                                                            name="request_key"
                                                                            value={keys[offer.offerKey]}
                                                                        />
                                                                        <input
                                                                            type="hidden"
                                                                            name="offer_key"
                                                                            value={offer.offerKey}
                                                                        />
                                                                        <input
                                                                            type="hidden"
                                                                            name="generation"
                                                                            value={offer.generation}
                                                                        />
                                                                        <input
                                                                            type="hidden"
                                                                            name="source_revision"
                                                                            value={offer.sourceRevision}
                                                                        />
                                                                        <input
                                                                            type="hidden"
                                                                            name="app_key"
                                                                            value={group.appKey}
                                                                        />
                                                                        <input
                                                                            type="hidden"
                                                                            name="policy"
                                                                            value="exact"
                                                                        />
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
                                    ) : (
                                        <button
                                            type="button"
                                            onClick={() => navigate({ show_sources: '1', page: String(page) })}
                                            className="mt-3 text-xs font-medium text-[#1d4ed8] hover:underline dark:text-[#9bbcff]"
                                        >
                                            Show {group.offerCount} {group.offerCount === 1 ? 'source' : 'sources'}
                                        </button>
                                    )}
                                </li>
                            ))}
                        </ul>
                    )}

                    <Pager
                        label="Catalog pages"
                        page={page}
                        perPage={perPage}
                        hasNext={hasNext}
                        onPage={(next) => navigate({ page: String(next), flatpak_page: String(flatpak.page) })}
                    />
                </section>
            </div>
        </>
    );
}

export default Object.assign(Catalog, {
    layout: (page: ReactNode) => <ManagerLayout>{page}</ManagerLayout>,
});
