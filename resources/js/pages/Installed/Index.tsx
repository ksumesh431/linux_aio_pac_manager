import { Form, Head, Link, router } from '@inertiajs/react';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';

import ManagerLayout from '../../layouts/ManagerLayout';
import { requestKey } from '../../lib/request';
import type { InstallationRow, Paginator } from '../../types/installation';

interface Props {
    installations: Paginator<InstallationRow>;
    updateFilter: string;
    updateCount: number;
}

interface DragState {
    key: string;
    name: string;
    source: string;
    x: number;
    y: number;
}

function formatTime(value: string | null) {
    if (!value) return 'never';
    return value.replace('T', ' ').replace('Z', '').slice(0, 16);
}

function reasonLabel(reason: string | null) {
    if (!reason) return 'not checked';
    return reason.replaceAll('_', ' ');
}

function updateSummary(row: InstallationRow) {
    const update = row.update;
    if (update.status === 'not_checked') {
        return {
            label: 'Not checked',
            detail: 'Check for updates to compare with the verified source.',
            tone: 'muted',
        };
    }
    if (update.status === 'available') {
        const stale = update.freshness !== 'fresh';
        return {
            label: stale ? 'Update available (stale)' : 'Update available',
            detail: `${row.version} → ${update.candidateVersion ?? 'newer version'} · ${
                update.candidateSourceLabel ?? row.sourceLabel
            } · checked ${formatTime(update.verifiedAt ?? update.checkedAt)}${stale ? ' · check again' : ''}`,
            tone: 'update',
        };
    }
    if (update.status === 'current') {
        const stale = update.freshness !== 'fresh';
        return {
            label: stale ? 'Up to date (stale)' : 'No updates found',
            detail: `Checked ${formatTime(update.verifiedAt ?? update.checkedAt)} · ${
                stale ? 'check again before trusting this result' : 'the verified source has no newer revision'
            }`,
            tone: 'ok',
        };
    }
    if (update.status === 'manual_input') {
        return {
            label: 'Manual review only',
            detail: `${reasonLabel(update.reasonCode)} · automatic update checks are not available for this copy`,
            tone: 'muted',
        };
    }
    if (update.status === 'blocked') {
        return {
            label: 'Update check blocked',
            detail: `${reasonLabel(update.reasonCode)}${
                update.lastErrorCode ? ` (${update.lastErrorCode})` : ''
            } · checked ${formatTime(update.checkedAt)}`,
            tone: 'warning',
        };
    }
    return {
        label: 'Update status unknown',
        detail: `${reasonLabel(update.lastErrorCode ?? update.reasonCode)} · checked ${formatTime(
            update.checkedAt,
        )}${update.verifiedAt ? ` · last verified ${formatTime(update.verifiedAt)}` : ''}`,
        tone: 'warning',
    };
}

function Installed({ installations, updateFilter, updateCount }: Props) {
    const rows = installations.data;
    const [drag, setDrag] = useState<DragState | null>(null);
    const dragRef = useRef<{
        key: string;
        pointerId: number;
        startX: number;
        startY: number;
        active: boolean;
        requestKey: string;
    } | null>(null);
    const suppressClick = useRef(false);
    const focusTargets = useRef<Record<string, HTMLButtonElement | null>>({});
    const removeKeys = useMemo(
        () => Object.fromEntries(rows.map((row) => [row.installationKey, requestKey()])),
        [installations],
    );
    const checkKeys = useMemo(
        () => Object.fromEntries(rows.map((row) => [row.installationKey, requestKey()])),
        [installations],
    );
    const acceptKeys = useMemo(
        () => Object.fromEntries(rows.map((row) => [row.installationKey, requestKey()])),
        [installations],
    );
    const updateKeys = useMemo(
        () => Object.fromEntries(rows.map((row) => [row.installationKey, requestKey()])),
        [installations],
    );
    const reviewKeys = useMemo(
        () => Object.fromEntries(rows.map((row) => [row.installationKey, requestKey()])),
        [installations],
    );
    const fileKeys = useMemo(
        () => Object.fromEntries(rows.map((row) => [row.installationKey, requestKey()])),
        [installations],
    );
    const batchUpdateKey = useMemo(() => requestKey(), [installations]);

    useEffect(() => {
        if (!drag) {
            return;
        }
        const cancel = () => {
            const current = dragRef.current;
            dragRef.current = null;
            setDrag(null);
            if (current) {
                focusTargets.current[current.key]?.focus();
            }
        };
        const onKey = (event: KeyboardEvent) => {
            if (event.key === 'Escape') {
                event.preventDefault();
                cancel();
            }
        };
        window.addEventListener('keydown', onKey);
        window.addEventListener('blur', cancel);
        return () => {
            window.removeEventListener('keydown', onKey);
            window.removeEventListener('blur', cancel);
        };
    }, [drag]);

    const begin = (row: InstallationRow, event: React.PointerEvent<HTMLDivElement>) => {
        if (!row.canRemove || event.button !== 0) return;
        const target = event.target as HTMLElement;
        if (target.closest('button, a, input, form')) return;
        dragRef.current = {
            key: row.installationKey,
            pointerId: event.pointerId,
            startX: event.clientX,
            startY: event.clientY,
            active: false,
            requestKey: requestKey(),
        };
        try {
            event.currentTarget.setPointerCapture(event.pointerId);
        } catch {
            // Synthetic pointers (tests) and some touch stacks cannot capture; hit-testing still works.
        }
    };

    const move = (row: InstallationRow, event: React.PointerEvent<HTMLDivElement>) => {
        const current = dragRef.current;
        if (!current || current.pointerId !== event.pointerId || current.key !== row.installationKey) return;
        if (!current.active) {
            const distance = Math.hypot(event.clientX - current.startX, event.clientY - current.startY);
            if (distance < 6) return;
            current.active = true;
        }
        event.preventDefault();
        setDrag({
            key: row.installationKey,
            name: row.name,
            source: row.sourceLabel,
            x: event.clientX,
            y: event.clientY,
        });
    };

    const finish = (row: InstallationRow, event: React.PointerEvent<HTMLDivElement>) => {
        const current = dragRef.current;
        dragRef.current = null;
        setDrag(null);
        if (!current || current.pointerId !== event.pointerId || !current.active) {
            return;
        }
        const hit = document.elementFromPoint(event.clientX, event.clientY)?.closest('[data-removal-target]');
        if (!hit) {
            focusTargets.current[row.installationKey]?.focus();
            return;
        }
        suppressClick.current = true;
        router.post('/removal-plans', {
            request_key: current.requestKey,
            installation_key: row.installationKey,
            revision: row.revision,
            mode: 'remove',
        });
    };

    const cancelDrag = (row: InstallationRow, event: React.PointerEvent<HTMLDivElement>) => {
        const current = dragRef.current;
        dragRef.current = null;
        setDrag(null);
        if (current && current.pointerId === event.pointerId) {
            focusTargets.current[row.installationKey]?.focus();
        }
    };

    return (
        <>
            <Head title="Installed" />

            <div className="mx-auto max-w-4xl px-6 py-10 lg:px-10">
                <header className="mb-8">
                    <h1 className="text-2xl font-semibold tracking-tight">Installed</h1>
                    <p className="mt-2 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                        Applications managed by AIO PAC Manager. Drag a row to the Remove target or use its button.
                    </p>
                    <div className="mt-4 flex flex-wrap items-center gap-2">
                        <Link
                            href="/installed"
                            preserveScroll
                            preserveState
                            aria-current={updateFilter === 'all' ? 'page' : undefined}
                            className={`rounded-md px-3 py-1.5 text-xs font-medium ${
                                updateFilter === 'all'
                                    ? 'bg-[#1b1b18] text-white dark:bg-[#ededec] dark:text-[#111110]'
                                    : 'border border-[#1b1b18]/15 dark:border-white/20'
                            }`}
                        >
                            All
                        </Link>
                        <Link
                            href="/installed?updates=available"
                            preserveScroll
                            preserveState
                            aria-current={updateFilter === 'available' ? 'page' : undefined}
                            className={`rounded-md px-3 py-1.5 text-xs font-medium ${
                                updateFilter === 'available'
                                    ? 'bg-[#1b1b18] text-white dark:bg-[#ededec] dark:text-[#111110]'
                                    : 'border border-[#1b1b18]/15 dark:border-white/20'
                            }`}
                        >
                            Updates ({updateCount})
                        </Link>
                        {rows.length > 0 && (
                            <Form action="/update-checks" method="post" className="ml-auto">
                                {({ processing }) => (
                                    <>
                                        <input type="hidden" name="request_key" value={batchUpdateKey} />
                                        {rows.map((row, index) => (
                                            <span key={row.installationKey}>
                                                <input
                                                    type="hidden"
                                                    name={`targets[${index}][installation_key]`}
                                                    value={row.installationKey}
                                                />
                                                <input
                                                    type="hidden"
                                                    name={`targets[${index}][revision]`}
                                                    value={row.revision}
                                                />
                                            </span>
                                        ))}
                                        <button
                                            type="submit"
                                            disabled={processing}
                                            className="rounded-md border border-[#1b1b18]/15 px-3 py-1.5 text-xs font-medium disabled:opacity-50 dark:border-white/20"
                                        >
                                            Check displayed apps ({rows.length})
                                        </button>
                                    </>
                                )}
                            </Form>
                        )}
                    </div>
                    <p className="mt-2 text-xs text-[#706f6c] dark:text-[#a1a09a]">
                        Update checks use the network to refresh verified source metadata. They do not download app
                        payloads or change installed files.
                    </p>
                </header>

                {rows.length === 0 ? (
                    <section className="rounded-xl border border-dashed border-[#d8d7d2] px-6 py-12 text-center dark:border-[#33332f]">
                        <h2 className="text-base font-medium">Nothing installed yet</h2>
                        <p className="mx-auto mt-2 max-w-sm text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            Applications you install will appear here.
                        </p>
                    </section>
                ) : (
                    <ul className="divide-y divide-[#e3e3e0] overflow-hidden rounded-xl border border-[#e3e3e0] dark:divide-[#2a2a27] dark:border-[#2a2a27]">
                        {rows.map((row) => (
                            <li key={row.installationKey} className="bg-white/60 dark:bg-[#161615]">
                                <div
                                    data-installation-key={row.installationKey}
                                    onPointerDown={(event) => begin(row, event)}
                                    onPointerMove={(event) => move(row, event)}
                                    onPointerUp={(event) => finish(row, event)}
                                    onPointerCancel={(event) => cancelDrag(row, event)}
                                    onClickCapture={(event) => {
                                        if (suppressClick.current) {
                                            suppressClick.current = false;
                                            event.preventDefault();
                                            event.stopPropagation();
                                        }
                                    }}
                                    className={`px-5 py-4 ${row.canRemove ? 'cursor-grab active:cursor-grabbing' : ''} ${
                                        drag?.key === row.installationKey ? 'bg-[#e8f0ff] dark:bg-[#12203a]' : ''
                                    }`}
                                >
                                    <div className="flex items-center gap-4">
                                        <span
                                            aria-hidden="true"
                                            className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-[#1b1b18]/5 text-sm font-semibold dark:bg-white/10"
                                        >
                                            {row.name.slice(0, 1).toUpperCase()}
                                        </span>
                                        <div className="min-w-0 flex-1">
                                            <p className="truncate text-sm font-medium">{row.name}</p>
                                            <p className="mt-0.5 truncate text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                                {row.version} · {row.providerLocation} · {row.sourceLabel}
                                            </p>
                                            {row.state === 'updating' && (
                                                <p className="mt-1 text-xs text-[#1d4ed8] dark:text-[#93b4ff]">
                                                    This app is being updated.{' '}
                                                    {row.openUpdateKey && (
                                                        <Link
                                                            href={`/activity/${row.openUpdateKey}`}
                                                            className="font-medium underline"
                                                        >
                                                            Open the update
                                                        </Link>
                                                    )}
                                                </p>
                                            )}
                                            {row.problemCode && (
                                                <p className="mt-1 text-xs text-[#7a2e1f] dark:text-[#f0b9a9]">
                                                    Needs attention: {row.problemCode.replaceAll('_', ' ')}
                                                </p>
                                            )}
                                            {(() => {
                                                const summary = updateSummary(row);
                                                const tone =
                                                    summary.tone === 'update'
                                                        ? 'text-[#1d4ed8] dark:text-[#93b4ff]'
                                                        : summary.tone === 'ok'
                                                          ? 'text-[#166534] dark:text-[#86efac]'
                                                          : summary.tone === 'warning'
                                                            ? 'text-[#7a2e1f] dark:text-[#f0b9a9]'
                                                            : 'text-[#706f6c] dark:text-[#a1a09a]';
                                                return (
                                                    <p className={`mt-1 text-xs ${tone}`}>
                                                        <span className="font-medium">{summary.label}</span>
                                                        {' · '}
                                                        {summary.detail}
                                                    </p>
                                                );
                                            })()}
                                        </div>
                                        <p className="hidden shrink-0 text-xs text-[#706f6c] sm:block dark:text-[#a1a09a]">
                                            {row.locationLabel}
                                        </p>
                                    </div>

                                    <div className="mt-3 flex flex-wrap items-center gap-2">
                                        {row.canOpen && (
                                            <Form
                                                action={`/installations/${row.installationKey}/launches`}
                                                method="post"
                                            >
                                                {({ processing }) => (
                                                    <>
                                                        <input type="hidden" name="revision" value={row.revision} />
                                                        <button
                                                            type="submit"
                                                            disabled={processing}
                                                            className="rounded-md bg-[#1b1b18] px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50 dark:bg-[#ededec] dark:text-[#111110]"
                                                        >
                                                            Open
                                                        </button>
                                                    </>
                                                )}
                                            </Form>
                                        )}
                                        {row.canReveal && (
                                            <Form
                                                action={`/installations/${row.installationKey}/reveals`}
                                                method="post"
                                            >
                                                {({ processing }) => (
                                                    <>
                                                        <input type="hidden" name="revision" value={row.revision} />
                                                        <button
                                                            type="submit"
                                                            disabled={processing}
                                                            className="rounded-md border border-[#1b1b18]/15 px-3 py-1.5 text-xs font-medium disabled:opacity-50 dark:border-white/20"
                                                        >
                                                            Show in folder
                                                        </button>
                                                    </>
                                                )}
                                            </Form>
                                        )}
                                        {row.canCheck && (
                                            <Form action={`/installations/${row.installationKey}/checks`} method="post">
                                                {({ processing }) => (
                                                    <>
                                                        <input
                                                            type="hidden"
                                                            name="request_key"
                                                            value={checkKeys[row.installationKey]}
                                                        />
                                                        <input type="hidden" name="revision" value={row.revision} />
                                                        <button
                                                            type="submit"
                                                            disabled={processing}
                                                            className="rounded-md border border-[#1b1b18]/15 px-3 py-1.5 text-xs font-medium disabled:opacity-50 dark:border-white/20"
                                                        >
                                                            {row.state === 'needs_repair' ? 'Check again' : 'Check'}
                                                        </button>
                                                    </>
                                                )}
                                            </Form>
                                        )}
                                        {row.canAcceptChanges && (
                                            <Form
                                                action={`/installations/${row.installationKey}/change-acceptances`}
                                                method="post"
                                            >
                                                {({ processing }) => (
                                                    <>
                                                        <input
                                                            type="hidden"
                                                            name="request_key"
                                                            value={acceptKeys[row.installationKey]}
                                                        />
                                                        <input type="hidden" name="revision" value={row.revision} />
                                                        <button
                                                            type="submit"
                                                            disabled={processing}
                                                            className="rounded-md border border-[#1b1b18]/15 px-3 py-1.5 text-xs font-medium disabled:opacity-50 dark:border-white/20"
                                                        >
                                                            Accept changes…
                                                        </button>
                                                    </>
                                                )}
                                            </Form>
                                        )}
                                        {row.update.canPlan && (
                                            <Form action="/update-plans" method="post">
                                                {({ processing }) => (
                                                    <>
                                                        <input
                                                            type="hidden"
                                                            name="request_key"
                                                            value={reviewKeys[row.installationKey]}
                                                        />
                                                        <input
                                                            type="hidden"
                                                            name="installation_key"
                                                            value={row.installationKey}
                                                        />
                                                        <input type="hidden" name="revision" value={row.revision} />
                                                        <input
                                                            type="hidden"
                                                            name="candidate_digest"
                                                            value={row.update.candidateDigest ?? ''}
                                                        />
                                                        <button
                                                            type="submit"
                                                            disabled={processing}
                                                            className="rounded-md border border-[#1d4ed8]/40 px-3 py-1.5 text-xs font-medium text-[#1d4ed8] disabled:opacity-50 dark:border-[#93b4ff]/40 dark:text-[#93b4ff]"
                                                        >
                                                            Review update
                                                        </button>
                                                    </>
                                                )}
                                            </Form>
                                        )}
                                        {row.canSelectFile && (
                                            <Form
                                                action={`/installations/${row.installationKey}/file-updates`}
                                                method="post"
                                            >
                                                {({ processing }) => (
                                                    <>
                                                        <input
                                                            type="hidden"
                                                            name="request_key"
                                                            value={fileKeys[row.installationKey]}
                                                        />
                                                        <input type="hidden" name="revision" value={row.revision} />
                                                        <button
                                                            type="submit"
                                                            disabled={processing}
                                                            className="rounded-md border border-[#1b1b18]/15 px-3 py-1.5 text-xs font-medium disabled:opacity-50 dark:border-white/20"
                                                        >
                                                            Select a newer file…
                                                        </button>
                                                    </>
                                                )}
                                            </Form>
                                        )}
                                        {row.canUpdateCheck && (
                                            <Form action="/update-checks" method="post">
                                                {({ processing }) => (
                                                    <>
                                                        <input
                                                            type="hidden"
                                                            name="request_key"
                                                            value={updateKeys[row.installationKey]}
                                                        />
                                                        <input
                                                            type="hidden"
                                                            name="targets[0][installation_key]"
                                                            value={row.installationKey}
                                                        />
                                                        <input
                                                            type="hidden"
                                                            name="targets[0][revision]"
                                                            value={row.revision}
                                                        />
                                                        <button
                                                            type="submit"
                                                            disabled={processing}
                                                            className="rounded-md border border-[#1b1b18]/15 px-3 py-1.5 text-xs font-medium disabled:opacity-50 dark:border-white/20"
                                                        >
                                                            {row.update.status === 'not_checked'
                                                                ? 'Check for updates'
                                                                : 'Check again'}
                                                        </button>
                                                    </>
                                                )}
                                            </Form>
                                        )}
                                        {row.canRemove && (
                                            <Form action="/removal-plans" method="post">
                                                {({ processing }) => (
                                                    <>
                                                        <input
                                                            type="hidden"
                                                            name="request_key"
                                                            value={removeKeys[row.installationKey]}
                                                        />
                                                        <input
                                                            type="hidden"
                                                            name="installation_key"
                                                            value={row.installationKey}
                                                        />
                                                        <input type="hidden" name="revision" value={row.revision} />
                                                        <input type="hidden" name="mode" value="remove" />
                                                        <button
                                                            ref={(element) => {
                                                                focusTargets.current[row.installationKey] = element;
                                                            }}
                                                            type="submit"
                                                            disabled={processing}
                                                            className="rounded-md px-3 py-1.5 text-xs font-medium text-[#7a2e1f] hover:bg-[#7a2e1f]/5 disabled:opacity-50 dark:text-[#f0b9a9] dark:hover:bg-white/10"
                                                        >
                                                            Remove…
                                                        </button>
                                                    </>
                                                )}
                                            </Form>
                                        )}
                                        {row.canRemoveMissing && (
                                            <Form action="/removal-plans" method="post">
                                                {({ processing }) => (
                                                    <>
                                                        <input
                                                            type="hidden"
                                                            name="request_key"
                                                            value={removeKeys[row.installationKey]}
                                                        />
                                                        <input
                                                            type="hidden"
                                                            name="installation_key"
                                                            value={row.installationKey}
                                                        />
                                                        <input type="hidden" name="revision" value={row.revision} />
                                                        <input
                                                            type="hidden"
                                                            name="mode"
                                                            value={row.removalMode ?? ''}
                                                        />
                                                        <button
                                                            type="submit"
                                                            disabled={processing}
                                                            className="rounded-md border border-[#e3b4a8] px-3 py-1.5 text-xs font-medium text-[#7a2e1f] disabled:opacity-50 dark:border-[#5a2f27] dark:text-[#f0b9a9]"
                                                        >
                                                            Remove record…
                                                        </button>
                                                    </>
                                                )}
                                            </Form>
                                        )}
                                    </div>
                                </div>
                            </li>
                        ))}
                    </ul>
                )}

                {installations.last_page > 1 && (
                    <nav aria-label="Pagination" className="mt-6 flex items-center justify-between text-sm">
                        {installations.current_page > 1 ? (
                            <Link
                                href={
                                    updateFilter === 'available'
                                        ? `/installed?updates=available&page=${installations.current_page - 1}`
                                        : `/installed?page=${installations.current_page - 1}`
                                }
                                preserveScroll
                                className="rounded-md px-3 py-2 font-medium text-[#4b4b47] hover:bg-[#1b1b18]/5 dark:text-[#c9c8c2] dark:hover:bg-white/10"
                            >
                                Previous
                            </Link>
                        ) : (
                            <span />
                        )}
                        <span className="text-xs text-[#706f6c] dark:text-[#a1a09a]">
                            Page {installations.current_page} of {installations.last_page}
                        </span>
                        {installations.current_page < installations.last_page ? (
                            <Link
                                href={
                                    updateFilter === 'available'
                                        ? `/installed?updates=available&page=${installations.current_page + 1}`
                                        : `/installed?page=${installations.current_page + 1}`
                                }
                                preserveScroll
                                className="rounded-md px-3 py-2 font-medium text-[#4b4b47] hover:bg-[#1b1b18]/5 dark:text-[#c9c8c2] dark:hover:bg-white/10"
                            >
                                Next
                            </Link>
                        ) : (
                            <span />
                        )}
                    </nav>
                )}
            </div>

            {drag && (
                <div
                    data-removal-target
                    className="fixed inset-x-0 bottom-6 z-50 mx-auto w-[min(34rem,calc(100vw-3rem))] rounded-xl border-2 border-dashed border-[#b42318] bg-[#fff4f0] p-5 text-center shadow-lg dark:border-[#f0b9a9] dark:bg-[#22110d]"
                >
                    <p className="text-sm font-semibold text-[#7a2e1f] dark:text-[#f0b9a9]">Drop to remove</p>
                    <p className="mt-1 text-sm text-[#4b4b47] dark:text-[#c9c8c2]">
                        {drag.name} · {drag.source}
                    </p>
                    <p className="mt-1 text-xs text-[#706f6c] dark:text-[#a1a09a]">
                        Release outside or press Escape to keep it.
                    </p>
                </div>
            )}
        </>
    );
}

export default Object.assign(Installed, {
    layout: (page: ReactNode) => <ManagerLayout>{page}</ManagerLayout>,
});
