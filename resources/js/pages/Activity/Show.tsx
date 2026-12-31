import { Form, Head, Link, router } from '@inertiajs/react';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';

import ManagerLayout from '../../layouts/ManagerLayout';
import { requestKey } from '../../lib/request';
import type { OperationDetail, UpdatePlan } from '../../types/operation';

interface Props {
    operation: OperationDetail;
}

function stateLabel(state: string) {
    return state.replaceAll('_', ' ');
}

function statusText(operation: OperationDetail, state: string, phase: string | null) {
    const kind = operation.kind;
    switch (state) {
        case 'queued_plan':
        case 'planning':
            return kind === 'remove'
                ? 'Preparing removal…'
                : kind === 'check'
                  ? 'Preparing check…'
                  : kind === 'update_check'
                    ? 'Preparing update check…'
                    : kind === 'update'
                      ? 'Preparing update…'
                      : 'Preparing package…';
        case 'awaiting_review':
            return 'Ready to review';
        case 'awaiting_choice':
            return 'Choose an option';
        case 'queued_apply':
        case 'applying':
            if (kind === 'remove') {
                if (operation.removal?.provider === 'native') {
                    return phase === 'remove'
                        ? 'Removing with the system package manager…'
                        : 'Waiting for authorization…';
                }
                return 'Removing…';
            }
            if (kind === 'check') {
                return 'Checking installed files…';
            }
            if (kind === 'update_check') {
                return 'Checking for updates…';
            }
            if (kind === 'update') {
                return 'Updating…';
            }
            if (
                operation.deb?.mode === 'native' ||
                operation.dnf?.mode === 'native' ||
                operation.pacman?.mode === 'native'
            ) {
                return phase === 'install'
                    ? 'Installing with the system package manager…'
                    : 'Waiting for authorization…';
            }
            return 'Installing…';
        case 'verifying':
            return kind === 'remove'
                ? 'Verifying removal…'
                : kind === 'update'
                  ? 'Verifying update…'
                  : 'Verifying installation…';
        case 'publishing':
            return kind === 'remove' ? 'Finishing removal…' : 'Finishing…';
        case 'needs_repair':
        case 'queued_reconcile':
        case 'reconciling':
            return 'Needs attention';
        case 'succeeded':
            return kind === 'install'
                ? 'Installed'
                : kind === 'remove'
                  ? 'Removed'
                  : kind === 'check'
                    ? 'Check complete'
                    : kind === 'update_check'
                      ? 'Update check complete'
                      : kind === 'update'
                        ? 'Updated'
                        : stateLabel(state);
        case 'failed':
            return 'Failed';
        case 'cancelled':
            return 'Cancelled';
        default:
            return stateLabel(state);
    }
}

const activeStates = [
    'queued_plan',
    'planning',
    'queued_apply',
    'applying',
    'verifying',
    'publishing',
    'queued_reconcile',
    'reconciling',
];

function size(bytes: number | null) {
    return bytes === null ? 'Not known' : `${(bytes / 1_000_000).toFixed(1)} MB`;
}

function UpdateDetails({ update }: { update: UpdatePlan }) {
    const label = 'text-[#706f6c] dark:text-[#a1a09a]';
    const changes = (items: string[]) => (items.length === 0 ? 'None' : items.join(', '));
    return (
        <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
            <h2 className="text-base font-medium">Update details</h2>
            <dl className="mt-3 grid grid-cols-[9rem_1fr] gap-y-1 text-sm">
                <dt className={label}>App</dt>
                <dd>{update.displayName}</dd>
                <dt className={label}>Installed copy</dt>
                <dd>
                    {update.provider} · {update.profile} · {update.installationKey.slice(0, 8)}
                </dd>
                <dt className={label}>Version</dt>
                <dd>
                    {update.currentVersion} → {update.candidateVersion}
                </dd>
                <dt className={label}>Source</dt>
                <dd>{update.sourceLabel}</dd>
                <dt className={label}>Permissions</dt>
                <dd>{changes(update.details.permissionChanges)}</dd>
                <dt className={label}>Other packages</dt>
                <dd>{changes(update.details.dependencyChanges)}</dd>
                <dt className={label}>Download</dt>
                <dd>{size(update.details.downloadBytes)}</dd>
                <dt className={label}>Free space needed</dt>
                <dd>{size(update.details.diskBytes)}</dd>
                <dt className={label}>Your data</dt>
                <dd>{update.retainedDataLabel}</dd>
                <dt className={label}>Exact version</dt>
                <dd className="break-all font-mono text-xs">{update.candidatePin}</dd>
            </dl>
        </section>
    );
}

function ActivityShow({ operation }: Props) {
    const { review } = operation;
    const [liveState, setLiveState] = useState(operation.state);
    const [livePhase, setLivePhase] = useState<string | null>(operation.phase);
    const [logText, setLogText] = useState('');
    const logRef = useRef<HTMLPreElement | null>(null);
    const finished = ['succeeded', 'failed', 'cancelled'].includes(liveState);
    const waiting = activeStates.includes(liveState);
    const removal = review?.kind === 'remove';
    const missingEntry = review?.removal?.mode === 'missing_entry';
    const keepRef = useRef<HTMLButtonElement | null>(null);
    useEffect(() => {
        setLiveState(operation.state);
        setLivePhase(operation.phase);
    }, [operation.state, operation.phase]);
    useEffect(() => {
        let cancelled = false;
        const load = async () => {
            try {
                const response = await fetch(`/activity/${operation.operationKey}/log`, {
                    headers: { Accept: 'text/plain' },
                    cache: 'no-store',
                });
                if (response.ok) {
                    const text = await response.text();
                    if (!cancelled) setLogText((previous) => (previous === text ? previous : text));
                }
            } catch {
                // The log is best-effort; status polling still works.
            }
        };
        void load();
        return () => {
            cancelled = true;
        };
    }, [operation.operationKey, operation.state]);
    useEffect(() => {
        if (logRef.current) logRef.current.scrollTop = logRef.current.scrollHeight;
    }, [logText]);
    useEffect(() => {
        if (!activeStates.includes(operation.state)) return;
        let cancelled = false;
        let timer: number | undefined;
        const tick = async () => {
            if (cancelled) return;
            if (document.visibilityState === 'visible') {
                try {
                    const [response, logResponse] = await Promise.all([
                        fetch(`/activity/${operation.operationKey}/status`, {
                            headers: { Accept: 'application/json' },
                            cache: 'no-store',
                        }),
                        fetch(`/activity/${operation.operationKey}/log`, {
                            headers: { Accept: 'text/plain' },
                            cache: 'no-store',
                        }),
                    ]);
                    if (logResponse.ok) {
                        const text = await logResponse.text();
                        if (!cancelled) setLogText((previous) => (previous === text ? previous : text));
                    }
                    if (response.ok) {
                        const status = (await response.json()) as { state: string; phase: string | null };
                        if (!cancelled) {
                            setLiveState(status.state);
                            setLivePhase(status.phase ?? null);
                            if (!activeStates.includes(status.state)) {
                                router.reload({ only: ['operation'] });
                                return;
                            }
                        }
                    }
                } catch {
                    // A transient status read failure is retried on the next tick.
                }
            }
            if (!cancelled) timer = window.setTimeout(tick, 750);
        };
        timer = window.setTimeout(tick, 300);
        return () => {
            cancelled = true;
            if (timer !== undefined) window.clearTimeout(timer);
        };
    }, [operation.operationKey, operation.state]);
    useEffect(() => {
        if (operation.kind === 'install' && operation.state === 'succeeded') {
            document.title = `Installed · ${operation.label}`;
            try {
                if (typeof Notification !== 'undefined' && Notification.permission === 'granted') {
                    new Notification('AIO PAC Manager', { body: `${operation.label} is installed.` });
                }
            } catch {
                // Notifications are best-effort; the page already updates inline.
            }
        }
    }, [operation.kind, operation.state, operation.label]);
    const acceptKey = useMemo(() => requestKey(), [operation.operationKey, operation.revision]);
    const libraryRef = useRef<HTMLAnchorElement | null>(null);
    const confirmLabel =
        review?.kind === 'install'
            ? review.recipe
                ? 'Build and install'
                : 'Install'
            : review?.kind === 'check'
              ? review.check?.mode === 'accept'
                  ? 'Accept changes'
                  : 'Run check'
              : review?.kind === 'update_check'
                ? 'Check for updates'
                : review?.kind === 'update'
                  ? 'Update'
                  : review?.kind === 'source_change'
                    ? 'Apply source change'
                    : review?.kind === 'directory_sync'
                      ? 'Refresh directory'
                      : missingEntry
                        ? 'Remove missing entry'
                        : removal
                          ? 'Remove'
                          : 'Confirm';
    const reviewEffects =
        review?.install?.effects ??
        review?.tar?.effects ??
        review?.flatpak?.effects ??
        review?.deb?.effects ??
        review?.dnf?.effects ??
        review?.pacman?.effects ??
        review?.apk?.effects ??
        review?.xbps?.effects ??
        review?.slackware?.effects ??
        review?.recipe?.effects ??
        review?.removal?.effects ??
        review?.check?.effects ??
        review?.source?.effects ??
        review?.catalog?.effects ??
        review?.directory?.effects ??
        review?.updateCheck?.effects ??
        review?.update?.effects ??
        [];
    const reviewWarnings =
        review?.install?.warnings ??
        review?.tar?.warnings ??
        review?.flatpak?.warnings ??
        review?.deb?.warnings ??
        review?.dnf?.warnings ??
        review?.pacman?.warnings ??
        review?.apk?.warnings ??
        review?.xbps?.warnings ??
        review?.slackware?.warnings ??
        review?.recipe?.warnings ??
        review?.removal?.warnings ??
        review?.check?.warnings ??
        review?.source?.warnings ??
        review?.catalog?.warnings ??
        review?.directory?.warnings ??
        review?.updateCheck?.warnings ??
        review?.update?.warnings ??
        [];

    useEffect(() => {
        if (operation.kind === 'remove' && operation.state === 'succeeded') {
            libraryRef.current?.focus();
        }
    }, [operation.kind, operation.state]);

    useEffect(() => {
        if (!removal || operation.state !== 'awaiting_review') {
            return;
        }
        const onKey = (event: KeyboardEvent) => {
            if (event.key === 'Escape') {
                event.preventDefault();
                keepRef.current?.click();
            }
        };
        window.addEventListener('keydown', onKey);
        return () => window.removeEventListener('keydown', onKey);
    }, [removal, operation.state]);

    return (
        <>
            <Head title={operation.label} />

            <div className="mx-auto max-w-3xl px-6 py-10 lg:px-10">
                <Link
                    href="/activity"
                    className="text-sm font-medium text-[#706f6c] hover:text-[#1b1b18] dark:text-[#a1a09a] dark:hover:text-[#ededec]"
                >
                    ← Activity
                </Link>

                <header className="mt-5 mb-8">
                    <h1 className="text-2xl font-semibold tracking-tight">{operation.label}</h1>
                    <p role="status" className="mt-2 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                        {operation.kind} · {statusText(operation, liveState, livePhase)}
                        {waiting && (
                            <span
                                aria-hidden="true"
                                className="ml-2 inline-block h-3 w-3 animate-spin rounded-full border-2 border-[#1b1b18]/20 border-t-[#1b1b18] align-middle dark:border-white/20 dark:border-t-white"
                            />
                        )}
                    </p>
                </header>

                {operation.progressPermille !== null && (
                    <div className="mb-6">
                        <div className="h-1.5 overflow-hidden rounded-full bg-[#e3e3e0] dark:bg-[#2a2a27]">
                            <div
                                className="h-full rounded-full bg-[#2563eb] dark:bg-[#7aa2ff]"
                                style={{ width: `${Math.min(100, Math.max(0, operation.progressPermille / 10))}%` }}
                            />
                        </div>
                    </div>
                )}

                {operation.failure && (
                    <div
                        role="alert"
                        className="mb-6 rounded-lg border border-[#e3b4a8] bg-[#fff4f0] p-4 text-sm text-[#7a2e1f] dark:border-[#5a2f27] dark:bg-[#22110d] dark:text-[#f0b9a9]"
                    >
                        {operation.failure.code}
                        {operation.failure.detail ? `: ${operation.failure.detail}` : ''}
                    </div>
                )}

                {(waiting || logText.length > 0) && (
                    <section className="mb-6 overflow-hidden rounded-xl border border-[#e3e3e0] dark:border-[#2a2a27]">
                        <h2 className="border-b border-[#e3e3e0] bg-white px-5 py-3 text-sm font-medium dark:border-[#2a2a27] dark:bg-[#161615]">
                            Command output
                        </h2>
                        {logText ? (
                            <pre
                                ref={logRef}
                                className="max-h-72 overflow-auto whitespace-pre-wrap break-words bg-[#f6f5f2] p-4 font-mono text-xs leading-relaxed text-[#4b4b47] dark:bg-[#111110] dark:text-[#c9c8c2]"
                            >
                                {logText}
                            </pre>
                        ) : (
                            <p className="px-5 py-4 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                                Waiting for command output…
                            </p>
                        )}
                    </section>
                )}

                {operation.state === 'succeeded' && operation.installation && operation.installation.canOpen && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Installed</h2>
                        <p className="mt-1 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            {operation.installation.name} is ready in the library.
                        </p>
                        <div className="mt-4 flex flex-wrap items-center gap-2">
                            <Form
                                action={`/installations/${operation.installation.installationKey}/launches`}
                                method="post"
                            >
                                {({ processing }) => (
                                    <>
                                        <input type="hidden" name="revision" value={operation.installation?.revision} />
                                        <button
                                            type="submit"
                                            disabled={processing}
                                            className="rounded-md bg-[#1b1b18] px-4 py-2 text-sm font-medium text-white disabled:opacity-50 dark:bg-[#ededec] dark:text-[#111110]"
                                        >
                                            Open
                                        </button>
                                    </>
                                )}
                            </Form>
                            <Form
                                action={`/installations/${operation.installation.installationKey}/reveals`}
                                method="post"
                            >
                                {({ processing }) => (
                                    <>
                                        <input type="hidden" name="revision" value={operation.installation?.revision} />
                                        <button
                                            type="submit"
                                            disabled={processing}
                                            className="rounded-md border border-[#1b1b18]/15 px-4 py-2 text-sm font-medium disabled:opacity-50 dark:border-white/20"
                                        >
                                            Show in folder
                                        </button>
                                    </>
                                )}
                            </Form>
                            <Link
                                href="/installed"
                                className="rounded-md px-4 py-2 text-sm font-medium text-[#4b4b47] hover:bg-[#1b1b18]/5 dark:text-[#c9c8c2] dark:hover:bg-white/10"
                            >
                                Open library
                            </Link>
                        </div>
                    </section>
                )}

                {operation.state === 'succeeded' && operation.kind === 'remove' && (
                    <section className="mb-6 rounded-xl border border-[#d8d7d2] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Removed</h2>
                        <p className="mt-1 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            {operation.removal?.mode === 'missing_entry'
                                ? 'The manager metadata was removed. The application files were already gone; your documents and settings were kept.'
                                : 'The manager-owned copy and its launcher were removed. Your original file and application data were kept.'}
                        </p>
                        <div className="mt-4">
                            <Link
                                ref={libraryRef}
                                href="/installed"
                                className="rounded-md border border-[#1b1b18]/15 px-4 py-2 text-sm font-medium dark:border-white/20"
                            >
                                Open library
                            </Link>
                        </div>
                    </section>
                )}

                {operation.state === 'succeeded' && operation.kind === 'catalog_sync' && (
                    <section className="mb-6 rounded-xl border border-[#d8d7d2] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Catalog refreshed</h2>
                        <p className="mt-1 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            {operation.review?.catalog?.label
                                ? `${operation.review.catalog.label} offers are published from the verified source.`
                                : 'The verified source offers are published.'}
                        </p>
                        <div className="mt-4">
                            <Link
                                href="/"
                                className="rounded-md border border-[#1b1b18]/15 px-4 py-2 text-sm font-medium dark:border-white/20"
                            >
                                Open catalog
                            </Link>
                        </div>
                    </section>
                )}

                {operation.state === 'succeeded' && operation.kind === 'directory_sync' && (
                    <section className="mb-6 rounded-xl border border-[#d8d7d2] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Popular directory refreshed</h2>
                        <p className="mt-1 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            {operation.review?.directory?.sequence
                                ? `Sequence ${operation.review.directory.sequence} is verified and available for one-click additions.`
                                : 'The verified directory is now available for one-click additions.'}
                        </p>
                        <Link
                            href="/repositories"
                            className="mt-4 inline-block rounded-md border border-[#1b1b18]/15 px-4 py-2 text-sm font-medium dark:border-white/20"
                        >
                            Open repositories
                        </Link>
                    </section>
                )}

                {operation.state === 'succeeded' && operation.kind === 'source_change' && (
                    <section className="mb-6 rounded-xl border border-[#d8d7d2] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Source updated</h2>
                        <p className="mt-1 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            Installed applications and their receipts were not changed.
                        </p>
                        <Link
                            href="/repositories"
                            className="mt-4 inline-block rounded-md border border-[#1b1b18]/15 px-4 py-2 text-sm font-medium dark:border-white/20"
                        >
                            Open repositories
                        </Link>
                    </section>
                )}

                {operation.state === 'succeeded' && operation.kind === 'check' && operation.installation && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">
                            {operation.check?.mode === 'accept' ? 'Changes accepted' : 'Check complete'}
                        </h2>
                        <p className="mt-1 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            {operation.installation.problemCode
                                ? `Needs attention: ${operation.installation.problemCode.replaceAll('_', ' ')}.`
                                : operation.check?.mode === 'accept'
                                  ? 'The app can be opened again.'
                                  : operation.check?.status === 'updated'
                                    ? 'The version that is installed now was recorded.'
                                    : operation.check?.status === 'unavailable'
                                      ? 'The package manager for this app did not answer. Nothing was changed.'
                                      : 'The installed copy matches its receipt.'}
                        </p>
                        <div className="mt-4 flex flex-wrap gap-2">
                            {operation.installation.canAcceptChanges && (
                                <Form
                                    action={`/installations/${operation.installation.installationKey}/change-acceptances`}
                                    method="post"
                                >
                                    {({ processing }) => (
                                        <>
                                            <input type="hidden" name="request_key" value={acceptKey} />
                                            <input
                                                type="hidden"
                                                name="revision"
                                                value={operation.installation?.revision}
                                            />
                                            <button
                                                type="submit"
                                                disabled={processing}
                                                className="rounded-md border border-[#1b1b18]/15 px-4 py-2 text-sm font-medium disabled:opacity-50 dark:border-white/20"
                                            >
                                                Accept changes…
                                            </button>
                                        </>
                                    )}
                                </Form>
                            )}
                            {operation.installation.canRemoveMissing && (
                                <Form action="/removal-plans" method="post">
                                    {({ processing }) => (
                                        <>
                                            <input type="hidden" name="request_key" value={operation.operationKey} />
                                            <input
                                                type="hidden"
                                                name="installation_key"
                                                value={operation.installation?.installationKey}
                                            />
                                            <input
                                                type="hidden"
                                                name="revision"
                                                value={operation.installation?.revision}
                                            />
                                            <input
                                                type="hidden"
                                                name="mode"
                                                value={operation.installation?.removalMode ?? ''}
                                            />
                                            <button
                                                type="submit"
                                                disabled={processing}
                                                className="rounded-md border border-[#e3b4a8] px-4 py-2 text-sm font-medium text-[#7a2e1f] disabled:opacity-50 dark:border-[#5a2f27] dark:text-[#f0b9a9]"
                                            >
                                                Remove record…
                                            </button>
                                        </>
                                    )}
                                </Form>
                            )}
                            <Link
                                href="/installed"
                                className="rounded-md px-4 py-2 text-sm font-medium text-[#4b4b47] hover:bg-[#1b1b18]/5 dark:text-[#c9c8c2] dark:hover:bg-white/10"
                            >
                                Open library
                            </Link>
                        </div>
                    </section>
                )}

                {operation.state === 'succeeded' && operation.kind === 'update_check' && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Update check complete</h2>
                        <p className="mt-1 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            Installed files and receipts were not changed. Results are also shown on the Installed page.
                        </p>
                        {operation.updateResults.length > 0 ? (
                            <ul className="mt-4 divide-y divide-[#e3e3e0] dark:divide-[#2a2a27]">
                                {operation.updateResults.map((result) => (
                                    <li key={result.installationKey} className="py-2 text-sm">
                                        <span className="font-medium">{result.name}</span>{' '}
                                        <span className="text-[#706f6c] dark:text-[#a1a09a]">
                                            {result.status.replaceAll('_', ' ')}
                                            {result.candidateVersion
                                                ? ` · ${result.currentVersion} → ${result.candidateVersion}`
                                                : ''}
                                            {result.reasonCode ? ` · ${result.reasonCode.replaceAll('_', ' ')}` : ''}
                                        </span>
                                    </li>
                                ))}
                            </ul>
                        ) : (
                            <p className="mt-3 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                                No update results were recorded.
                            </p>
                        )}
                        <div className="mt-4">
                            <Link
                                href="/installed"
                                className="rounded-md border border-[#1b1b18]/15 px-4 py-2 text-sm font-medium dark:border-white/20"
                            >
                                Open library
                            </Link>
                        </div>
                    </section>
                )}

                {operation.review?.updateCheck && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Update check details</h2>
                        <p className="mt-1 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            {operation.review.updateCheck.targetCount} target
                            {operation.review.updateCheck.targetCount === 1 ? '' : 's'} selected.
                        </p>
                        <ul className="mt-3 list-inside list-disc text-xs text-[#706f6c] dark:text-[#a1a09a]">
                            {operation.review.updateCheck.targets.map((target) => (
                                <li key={target.installationKey}>
                                    {target.name} · {target.version} · {target.provider} · {target.sourceLabel}
                                </li>
                            ))}
                        </ul>
                    </section>
                )}

                {operation.review?.update && <UpdateDetails update={operation.review.update} />}

                {operation.review?.directory && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Popular directory details</h2>
                        <dl className="mt-3 grid grid-cols-[9rem_1fr] gap-y-1 text-sm">
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Endpoint</dt>
                            <dd className="break-all font-mono text-xs">{operation.review.directory.endpoint}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Current sequence</dt>
                            <dd>{operation.review.directory.sequence ?? 'none'}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Last checked</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.review.directory.checkedAt ?? 'never'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Expires</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.review.directory.expiresAt ?? 'none'}
                            </dd>
                        </dl>
                    </section>
                )}

                {operation.state === 'awaiting_choice' && review && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Choose an option</h2>
                        <p className="mt-1 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            The plan needs one choice before it can be reviewed.
                            {review.choices.some((choice) => choice.includes('@sha256:')) &&
                                ' Each package target is bound to a pinned profile revision.'}
                        </p>
                        <Form action={`/activity/${operation.operationKey}/choices`} method="post" className="mt-4">
                            {({ processing }) => (
                                <>
                                    <input type="hidden" name="revision" value={operation.revision} />
                                    <div className="flex flex-col gap-2">
                                        {review.choices.map((choice) => (
                                            <label
                                                key={choice}
                                                className="flex items-center gap-3 rounded-md border border-[#e3e3e0] px-3 py-2 text-sm dark:border-[#2a2a27]"
                                            >
                                                <input type="radio" name="choice_id" value={choice} required />
                                                <span className="break-all font-mono text-xs">{choice}</span>
                                            </label>
                                        ))}
                                    </div>
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="mt-4 rounded-md bg-[#1b1b18] px-4 py-2 text-sm font-medium text-white disabled:opacity-50 dark:bg-[#ededec] dark:text-[#111110]"
                                    >
                                        Continue
                                    </button>
                                </>
                            )}
                        </Form>
                    </section>
                )}

                {operation.install && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">AppImage details</h2>
                        <dl className="mt-3 grid grid-cols-[8rem_1fr] gap-y-1 text-sm">
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Name</dt>
                            <dd>{operation.install.displayName}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Version</dt>
                            <dd>{operation.install.version}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Architecture</dt>
                            <dd>{operation.install.arch}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Layout</dt>
                            <dd>{operation.install.imageKind}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Location</dt>
                            <dd className="font-mono text-xs">{operation.install.locationLabel}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Staged SHA-256</dt>
                            <dd className="break-all font-mono text-xs">{operation.install.sourceSha256}</dd>
                        </dl>
                        {operation.install.warnings.length > 0 && (
                            <ul className="mt-3 list-inside list-disc text-xs text-[#7a2e1f] dark:text-[#f0b9a9]">
                                {operation.install.warnings.map((warning) => (
                                    <li key={warning}>{warning}</li>
                                ))}
                            </ul>
                        )}
                    </section>
                )}

                {operation.tar && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Archive details</h2>
                        <dl className="mt-3 grid grid-cols-[9rem_1fr] gap-y-1 text-sm">
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Name</dt>
                            <dd>{operation.tar.displayName}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Version</dt>
                            <dd>{operation.tar.version}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Compression</dt>
                            <dd>{operation.tar.compression}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Entry</dt>
                            <dd className="font-mono text-xs">{operation.tar.entry ?? 'Choose an executable'}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Entries</dt>
                            <dd>
                                {operation.tar.entryCount} · {Math.round(operation.tar.expandedBytes / 1024)} KiB
                                expanded
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Staged SHA-256</dt>
                            <dd className="break-all font-mono text-xs">{operation.tar.sourceSha256}</dd>
                        </dl>
                        {operation.tar.warnings.length > 0 && (
                            <ul className="mt-3 list-inside list-disc text-xs text-[#7a2e1f] dark:text-[#f0b9a9]">
                                {operation.tar.warnings.map((warning) => (
                                    <li key={warning}>{warning}</li>
                                ))}
                            </ul>
                        )}
                    </section>
                )}

                {operation.flatpak && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Flatpak details</h2>
                        <dl className="mt-3 grid grid-cols-[9rem_1fr] gap-y-1 text-sm">
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Name</dt>
                            <dd>{operation.flatpak.displayName}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Reference</dt>
                            <dd className="break-all font-mono text-xs">{operation.flatpak.reference}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Commit</dt>
                            <dd className="break-all font-mono text-xs">{operation.flatpak.commit}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Origin</dt>
                            <dd>{operation.flatpak.bundle ? 'Bundle' : operation.flatpak.remote}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Branch</dt>
                            <dd>
                                {operation.flatpak.branch} · {operation.flatpak.arch}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Download</dt>
                            <dd>
                                {Math.round(operation.flatpak.downloadBytes / 1024)} KiB ·{' '}
                                {Math.round(operation.flatpak.installedBytes / 1024)} KiB installed
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Transaction</dt>
                            <dd className="break-all font-mono text-xs">{operation.flatpak.resolvedRefs.join(', ')}</dd>
                        </dl>
                        {operation.flatpak.warnings.length > 0 && (
                            <ul className="mt-3 list-inside list-disc text-xs text-[#7a2e1f] dark:text-[#f0b9a9]">
                                {operation.flatpak.warnings.map((warning) => (
                                    <li key={warning}>{warning}</li>
                                ))}
                            </ul>
                        )}
                    </section>
                )}

                {operation.dnf && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Fedora RPM details</h2>
                        <dl className="mt-3 grid grid-cols-[9rem_1fr] gap-y-1 text-sm">
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Package</dt>
                            <dd className="break-all font-mono text-xs">{operation.dnf.nevra}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Profile</dt>
                            <dd className="font-mono text-xs">{operation.dnf.profile}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Target</dt>
                            <dd className="break-all font-mono text-xs">{operation.dnf.targetId}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Pinned revision</dt>
                            <dd className="break-all font-mono text-xs">{operation.dnf.targetRevision}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Trust</dt>
                            <dd>
                                {operation.dnf.mode === 'native'
                                    ? 'Host DNF5 repositories (system package manager)'
                                    : operation.dnf.trust === 'official_repository'
                                      ? 'Official Fedora repositories (pinned package-signing key)'
                                      : operation.dnf.trust === 'package_signed'
                                        ? 'Package-signed repository; repository metadata is transport-only'
                                        : 'Local input (origin not verified)'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Requirements</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.dnf.declaredDependencies.length > 0
                                    ? operation.dnf.declaredDependencies.join(', ')
                                    : 'none'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Approved transaction</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.dnf.resolved.length > 0 ? operation.dnf.resolved.join(', ') : 'none'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Entry</dt>
                            <dd className="break-all font-mono text-xs">{operation.dnf.executable.join(' ')}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Artifact</dt>
                            <dd className="break-all font-mono text-xs">{operation.dnf.sourceSha256}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Runtime</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.dnf.mode === 'native'
                                    ? 'Host system (no container)'
                                    : `${operation.dnf.runtimeReference} @ ${operation.dnf.runtimeDigest.slice(0, 19)}…`}
                            </dd>
                        </dl>
                        {operation.dnf.warnings.length > 0 && (
                            <ul className="mt-3 list-inside list-disc text-xs text-[#7a2e1f] dark:text-[#f0b9a9]">
                                {operation.dnf.warnings.map((warning) => (
                                    <li key={warning}>{warning}</li>
                                ))}
                            </ul>
                        )}
                    </section>
                )}

                {operation.recipe && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">AUR recipe details</h2>
                        <dl className="mt-3 grid grid-cols-[9rem_1fr] gap-y-1 text-sm">
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Package base</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.recipe.pkgbase} {operation.recipe.version}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Outputs</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.recipe.outputs.join(', ')}
                                {operation.recipe.selectedOutput
                                    ? ` · selected ${operation.recipe.selectedOutput}`
                                    : ''}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Maintainer</dt>
                            <dd>
                                {operation.recipe.maintainer || 'unclaimed'} · {operation.recipe.status}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Recipe digest</dt>
                            <dd className="break-all font-mono text-xs">{operation.recipe.graphDigest}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Snapshot</dt>
                            <dd className="break-all font-mono text-xs">{operation.recipe.snapshotSha256}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Runtime deps</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.recipe.depends.length > 0 ? operation.recipe.depends.join(', ') : 'none'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Build deps</dt>
                            <dd className="break-all font-mono text-xs">
                                {[...operation.recipe.makedepends, ...operation.recipe.checkdepends].length > 0
                                    ? [...operation.recipe.makedepends, ...operation.recipe.checkdepends].join(', ')
                                    : 'none'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">AUR deps</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.recipe.aurDependencies.length > 0
                                    ? operation.recipe.aurDependencies.join(', ')
                                    : 'none (no silent recursive builds)'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Builder</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.recipe.builderImage} @ {operation.recipe.builderDigest.slice(0, 19)}… ·{' '}
                                {operation.recipe.memoryLimitMb} MiB · {operation.recipe.cpus} CPU · pids{' '}
                                {operation.recipe.pidsLimit}
                            </dd>
                        </dl>
                        <div className="mt-4 border-t border-[#e3e3e0] pt-4 dark:border-[#2a2a27]">
                            <h3 className="text-sm font-medium">Reviewed files</h3>
                            <ul className="mt-2 space-y-2">
                                {operation.recipe.files.map((file) => (
                                    <li key={file.path}>
                                        <details>
                                            <summary className="cursor-pointer font-mono text-xs">
                                                {file.path} · {file.size} B · {file.sha256.slice(0, 12)}…
                                            </summary>
                                            <pre className="mt-2 max-h-72 overflow-auto rounded-md bg-[#f5f4f0] p-3 font-mono text-[11px] dark:bg-[#0b0b0a]">
                                                {file.text ?? 'binary file'}
                                            </pre>
                                        </details>
                                    </li>
                                ))}
                            </ul>
                            {operation.recipe.sources.length > 0 && (
                                <p className="mt-3 break-all font-mono text-xs">
                                    Pinned inputs:{' '}
                                    {operation.recipe.sources
                                        .map((source) => `${source.name} ${source.checksum.slice(0, 12)}…`)
                                        .join(', ')}
                                </p>
                            )}
                        </div>
                        {operation.recipe.warnings.length > 0 && (
                            <ul className="mt-3 list-inside list-disc text-xs text-[#7a2e1f] dark:text-[#f0b9a9]">
                                {operation.recipe.warnings.map((warning) => (
                                    <li key={warning}>{warning}</li>
                                ))}
                            </ul>
                        )}
                    </section>
                )}

                {operation.pacman && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Arch pacman details</h2>
                        <dl className="mt-3 grid grid-cols-[9rem_1fr] gap-y-1 text-sm">
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Package</dt>
                            <dd className="break-all font-mono text-xs">{operation.pacman.packageName}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Profile</dt>
                            <dd className="font-mono text-xs">{operation.pacman.profile}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Target</dt>
                            <dd className="break-all font-mono text-xs">{operation.pacman.targetId}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Pinned revision</dt>
                            <dd className="break-all font-mono text-xs">{operation.pacman.targetRevision}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Snapshot</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.pacman.mode === 'native'
                                    ? 'Host system package database'
                                    : `${operation.pacman.snapshot} · ${operation.pacman.snapshotDigest.slice(0, 19)}…`}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Trust</dt>
                            <dd>
                                {operation.pacman.mode === 'native'
                                    ? 'Host pacman repositories (system package manager)'
                                    : operation.pacman.trust === 'official_repository'
                                      ? 'Official Arch repository with a signed database'
                                      : operation.pacman.trust === 'custom_signed_repository'
                                        ? 'Separately signed Arch repository; database signature checked'
                                        : 'Local input (origin not verified)'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Requirements</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.pacman.declaredDependencies.length > 0
                                    ? operation.pacman.declaredDependencies.join(', ')
                                    : 'none'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Approved transaction</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.pacman.resolved.length > 0
                                    ? operation.pacman.resolved
                                          .map((target) => `${target.name}-${target.version}`)
                                          .join(', ')
                                    : 'none'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Entry</dt>
                            <dd className="break-all font-mono text-xs">{operation.pacman.executable.join(' ')}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Artifact</dt>
                            <dd className="break-all font-mono text-xs">{operation.pacman.sourceSha256}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Runtime</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.pacman.mode === 'native'
                                    ? 'Host system (no container)'
                                    : `${operation.pacman.runtimeReference} @ ${operation.pacman.runtimeDigest.slice(0, 19)}…`}
                            </dd>
                        </dl>
                        {operation.pacman.warnings.length > 0 && (
                            <ul className="mt-3 list-inside list-disc text-xs text-[#7a2e1f] dark:text-[#f0b9a9]">
                                {operation.pacman.warnings.map((warning) => (
                                    <li key={warning}>{warning}</li>
                                ))}
                            </ul>
                        )}
                    </section>
                )}

                {operation.apk && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Alpine apk details</h2>
                        <dl className="mt-3 grid grid-cols-[9rem_1fr] gap-y-1 text-sm">
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Package</dt>
                            <dd className="break-all font-mono text-xs">{operation.apk.packageName}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Profile</dt>
                            <dd className="font-mono text-xs">{operation.apk.profile}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Target</dt>
                            <dd className="break-all font-mono text-xs">{operation.apk.targetId}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Pinned revision</dt>
                            <dd className="break-all font-mono text-xs">{operation.apk.targetRevision}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Index</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.apk.snapshot} · {operation.apk.snapshotDigest.slice(0, 19)}…
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Trust</dt>
                            <dd>
                                {operation.apk.trust === 'signed_repository'
                                    ? 'Signed Alpine index and package RSA signature checked'
                                    : 'Local input (origin not verified)'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Requirements</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.apk.declaredDependencies.length > 0
                                    ? operation.apk.declaredDependencies.join(', ')
                                    : 'none'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Approved transaction</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.apk.resolved.length > 0
                                    ? operation.apk.resolved
                                          .map((target) => `${target.name}-${target.version}`)
                                          .join(', ')
                                    : 'none'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Entry</dt>
                            <dd className="break-all font-mono text-xs">{operation.apk.executable.join(' ')}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Artifact</dt>
                            <dd className="break-all font-mono text-xs">{operation.apk.sourceSha256}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Runtime</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.apk.runtimeReference} @ {operation.apk.runtimeDigest.slice(0, 19)}…
                            </dd>
                        </dl>
                        {operation.apk.warnings.length > 0 && (
                            <ul className="mt-3 list-inside list-disc text-xs text-[#7a2e1f] dark:text-[#f0b9a9]">
                                {operation.apk.warnings.map((warning) => (
                                    <li key={warning}>{warning}</li>
                                ))}
                            </ul>
                        )}
                    </section>
                )}

                {operation.xbps && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Void XBPS details</h2>
                        <dl className="mt-3 grid grid-cols-[9rem_1fr] gap-y-1 text-sm">
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Package</dt>
                            <dd className="break-all font-mono text-xs">{operation.xbps.packageName}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Profile</dt>
                            <dd className="font-mono text-xs">{operation.xbps.profile}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Target</dt>
                            <dd className="break-all font-mono text-xs">{operation.xbps.targetId}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Pinned revision</dt>
                            <dd className="break-all font-mono text-xs">{operation.xbps.targetRevision}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Repodata</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.xbps.snapshot} · {operation.xbps.snapshotDigest.slice(0, 19)}…
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Trust</dt>
                            <dd>
                                {operation.xbps.trust === 'signed_repository'
                                    ? 'Pinned Void repodata and native package signature checked'
                                    : 'Local input (origin not verified)'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Requirements</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.xbps.declaredDependencies.length > 0
                                    ? operation.xbps.declaredDependencies.join(', ')
                                    : 'none'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Approved transaction</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.xbps.resolved.length > 0
                                    ? operation.xbps.resolved
                                          .map((target) => `${target.name}-${target.version}`)
                                          .join(', ')
                                    : 'none'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Entry</dt>
                            <dd className="break-all font-mono text-xs">{operation.xbps.executable.join(' ')}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Artifact</dt>
                            <dd className="break-all font-mono text-xs">{operation.xbps.sourceSha256}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Runtime</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.xbps.runtimeReference} @ {operation.xbps.runtimeDigest.slice(0, 19)}…
                            </dd>
                        </dl>
                        {operation.xbps.warnings.length > 0 && (
                            <ul className="mt-3 list-inside list-disc text-xs text-[#7a2e1f] dark:text-[#f0b9a9]">
                                {operation.xbps.warnings.map((warning) => (
                                    <li key={warning}>{warning}</li>
                                ))}
                            </ul>
                        )}
                    </section>
                )}

                {operation.slackware && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Slackware pkgtools details</h2>
                        <dl className="mt-3 grid grid-cols-[9rem_1fr] gap-y-1 text-sm">
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Package</dt>
                            <dd className="break-all font-mono text-xs">{operation.slackware.packageName}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Profile</dt>
                            <dd className="font-mono text-xs">{operation.slackware.profile}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Target</dt>
                            <dd className="break-all font-mono text-xs">{operation.slackware.targetId}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Pinned revision</dt>
                            <dd className="break-all font-mono text-xs">{operation.slackware.targetRevision}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Release tree</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.slackware.snapshot} · {operation.slackware.snapshotDigest.slice(0, 19)}…
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Trust</dt>
                            <dd>
                                {operation.slackware.trust === 'signed_release_tree'
                                    ? 'Signed Slackware release tree and package signature checked'
                                    : 'Local input (origin not verified)'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Requirements</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.slackware.declaredDependencies.length > 0
                                    ? operation.slackware.declaredDependencies.join(', ')
                                    : 'none'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Hooks</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.slackware.scripts.length > 0
                                    ? operation.slackware.scripts.map((script) => script.name).join(', ')
                                    : 'none'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Interpreter</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.slackware.interpreter ?? 'script / none'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Entry</dt>
                            <dd className="break-all font-mono text-xs">{operation.slackware.executable.join(' ')}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Artifact</dt>
                            <dd className="break-all font-mono text-xs">{operation.slackware.sourceSha256}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Runtime</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.slackware.runtimeReference} @{' '}
                                {operation.slackware.runtimeDigest.slice(0, 19)}…
                            </dd>
                        </dl>
                        {operation.slackware.warnings.length > 0 && (
                            <ul className="mt-3 list-inside list-disc text-xs text-[#7a2e1f] dark:text-[#f0b9a9]">
                                {operation.slackware.warnings.map((warning) => (
                                    <li key={warning}>{warning}</li>
                                ))}
                            </ul>
                        )}
                    </section>
                )}
                {operation.deb && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Package details</h2>
                        <dl className="mt-3 grid grid-cols-[9rem_1fr] gap-y-1 text-sm">
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Package</dt>
                            <dd>
                                {operation.deb.nativeId} {operation.deb.version} ({operation.deb.arch})
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Profile</dt>
                            <dd className="font-mono text-xs">{operation.deb.profile}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Target</dt>
                            <dd className="break-all font-mono text-xs">{operation.deb.targetId}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Pinned revision</dt>
                            <dd className="break-all font-mono text-xs">{operation.deb.targetRevision}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Trust</dt>
                            <dd>
                                {operation.deb.mode === 'native'
                                    ? 'Host APT repositories (system package manager)'
                                    : operation.deb.trust === 'official_repository'
                                      ? 'Official distribution repositories (pinned archive key)'
                                      : operation.deb.trust === 'signed_suite'
                                        ? 'Signed APT suite'
                                        : 'Local input (origin not verified)'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Declared dependencies</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.deb.declaredDependencies.length > 0
                                    ? operation.deb.declaredDependencies.join(', ')
                                    : 'none'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Resolved transaction</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.deb.resolved.length > 0 ? operation.deb.resolved.join(', ') : 'none'}
                            </dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Entry</dt>
                            <dd className="break-all font-mono text-xs">{operation.deb.executable.join(' ')}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Artifact</dt>
                            <dd className="break-all font-mono text-xs">{operation.deb.sourceSha256}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Runtime</dt>
                            <dd className="break-all font-mono text-xs">
                                {operation.deb.mode === 'native'
                                    ? 'Host system (no container)'
                                    : `${operation.deb.runtimeReference} @ ${operation.deb.runtimeDigest.slice(0, 19)}…`}
                            </dd>
                        </dl>
                        {operation.deb.warnings.length > 0 && (
                            <ul className="mt-3 list-inside list-disc text-xs text-[#7a2e1f] dark:text-[#f0b9a9]">
                                {operation.deb.warnings.map((warning) => (
                                    <li key={warning}>{warning}</li>
                                ))}
                            </ul>
                        )}
                    </section>
                )}

                {operation.catalog && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Catalog refresh</h2>
                        <dl className="mt-3 grid grid-cols-[9rem_1fr] gap-y-1 text-sm">
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Source</dt>
                            <dd>{operation.catalog.label}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Revision</dt>
                            <dd>{operation.catalog.sourceRevision}</dd>
                        </dl>
                        <ul className="mt-3 list-inside list-disc text-sm text-[#4b4b47] dark:text-[#c9c8c2]">
                            {operation.catalog.effects.map((effect) => (
                                <li key={effect}>{effect}</li>
                            ))}
                        </ul>
                    </section>
                )}

                {operation.source && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Source change</h2>
                        <dl className="mt-3 grid grid-cols-[9rem_1fr] gap-y-1 text-sm">
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Action</dt>
                            <dd>{operation.source.action}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Label</dt>
                            <dd>{operation.source.label}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Endpoint</dt>
                            <dd className="break-all font-mono text-xs">{operation.source.endpointLabel}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Fingerprint</dt>
                            <dd className="break-all font-mono text-xs">{operation.source.fingerprint}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Enabled</dt>
                            <dd>{operation.source.enabled ? 'Yes' : 'No (draft)'}</dd>
                            {operation.source.current && (
                                <>
                                    <dt className="text-[#706f6c] dark:text-[#a1a09a]">Current</dt>
                                    <dd>
                                        {operation.source.current.label} · revision {operation.source.current.revision}
                                    </dd>
                                </>
                            )}
                        </dl>
                    </section>
                )}

                {(review?.selection ?? operation.selection) && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Source selection</h2>
                        {(() => {
                            const selection = review?.selection ?? operation.selection;
                            if (!selection) return null;
                            return (
                                <>
                                    <dl className="mt-3 grid grid-cols-[9rem_1fr] gap-y-1 text-sm">
                                        <dt className="text-[#706f6c] dark:text-[#a1a09a]">Chosen source</dt>
                                        <dd>
                                            {selection.chosenSourceLabel} · {selection.chosenProvider}/
                                            {selection.chosenProfile} · {selection.chosenVersion} ·{' '}
                                            {selection.chosenArch}
                                        </dd>
                                        <dt className="text-[#706f6c] dark:text-[#a1a09a]">Why</dt>
                                        <dd>{selection.explanation}</dd>
                                        <dt className="text-[#706f6c] dark:text-[#a1a09a]">Comparison</dt>
                                        <dd>{selection.comparison.replaceAll('_', ' ')}</dd>
                                        <dt className="text-[#706f6c] dark:text-[#a1a09a]">Measured</dt>
                                        <dd>
                                            {selection.measuredAt} · {selection.candidateCount} candidates ·{' '}
                                            {selection.eligibleCount} eligible · {selection.measuredOriginCount} origins
                                            · {selection.probeBytes} probe bytes
                                        </dd>
                                        <dt className="text-[#706f6c] dark:text-[#a1a09a]">Cache</dt>
                                        <dd>
                                            {selection.cacheFlag
                                                ? 'already downloaded'
                                                : selection.usedRecentMeasurements
                                                  ? 'using recent measurements'
                                                  : 'fresh probe'}
                                        </dd>
                                    </dl>
                                    <ul className="mt-3 space-y-1 text-xs text-[#4b4b47] dark:text-[#c9c8c2]">
                                        {selection.candidates.map((candidate) => (
                                            <li key={candidate.offerKey}>
                                                {candidate.provider}/{candidate.profile} · {candidate.sourceKey} ·{' '}
                                                {candidate.state.replaceAll('_', ' ')}
                                                {candidate.cached && ' · already downloaded'}
                                                {candidate.estimatedMs !== null &&
                                                    ` · ${candidate.estimatedMs} ms estimated`}
                                                {candidate.reasonCodes.length > 0 &&
                                                    ` · ${candidate.reasonCodes.join(', ')}`}
                                            </li>
                                        ))}
                                    </ul>
                                    <p className="mt-3 text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                        Manual override: cancel this plan and use Install from [source] in Discover to
                                        pin a specific offer.
                                    </p>
                                </>
                            );
                        })()}
                    </section>
                )}

                {operation.state === 'awaiting_review' && review && review.planDigest && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Review the plan</h2>
                        <dl className="mt-3 grid grid-cols-[8rem_1fr] gap-y-1 text-sm">
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Kind</dt>
                            <dd>{review.kind}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Target</dt>
                            <dd>{review.marker}</dd>
                            {review.choice && (
                                <>
                                    <dt className="text-[#706f6c] dark:text-[#a1a09a]">Choice</dt>
                                    <dd>{review.choice}</dd>
                                </>
                            )}
                            {review.expiresAt && (
                                <>
                                    <dt className="text-[#706f6c] dark:text-[#a1a09a]">Expires</dt>
                                    <dd>{new Date(review.expiresAt).toLocaleTimeString()}</dd>
                                </>
                            )}
                            {review.check && (
                                <>
                                    <dt className="text-[#706f6c] dark:text-[#a1a09a]">Check result</dt>
                                    <dd>{review.check.status.replaceAll('_', ' ')}</dd>
                                </>
                            )}
                        </dl>
                        {reviewEffects.length > 0 && (
                            <ul className="mt-3 list-inside list-disc text-sm text-[#4b4b47] dark:text-[#c9c8c2]">
                                {reviewEffects.map((effect) => (
                                    <li key={effect}>{effect}</li>
                                ))}
                            </ul>
                        )}
                        {reviewWarnings.length > 0 && (
                            <ul className="mt-2 list-inside list-disc text-xs text-[#7a2e1f] dark:text-[#f0b9a9]">
                                {reviewWarnings.map((warning) => (
                                    <li key={warning}>{warning}</li>
                                ))}
                            </ul>
                        )}
                        <Form
                            action={`/activity/${operation.operationKey}/confirmations`}
                            method="post"
                            className="mt-4 flex flex-col gap-3"
                        >
                            {({ processing }) => (
                                <>
                                    <input type="hidden" name="revision" value={operation.revision} />
                                    <input type="hidden" name="plan_digest" value={review.planDigest} />
                                    {review.requiredAcknowledgements.map((acknowledgement) => (
                                        <label key={acknowledgement} className="flex items-center gap-3 text-sm">
                                            <input
                                                type="checkbox"
                                                name="acknowledgements[]"
                                                value={acknowledgement}
                                                required
                                            />
                                            {acknowledgement.replaceAll('_', ' ')}
                                        </label>
                                    ))}
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="rounded-md bg-[#1b1b18] px-4 py-2 text-sm font-medium text-white disabled:opacity-50 dark:bg-[#ededec] dark:text-[#111110]"
                                    >
                                        {confirmLabel}
                                    </button>
                                    <span className="text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                        Nothing runs until you confirm.
                                    </span>
                                </>
                            )}
                        </Form>
                        {removal && (
                            <Form
                                action={`/activity/${operation.operationKey}/cancellations`}
                                method="post"
                                className="mt-3"
                            >
                                {({ processing }) => (
                                    <>
                                        <input type="hidden" name="revision" value={operation.revision} />
                                        <input type="hidden" name="destination" value="installed" />
                                        <button
                                            ref={keepRef}
                                            type="submit"
                                            autoFocus
                                            disabled={processing}
                                            className="rounded-md border border-[#1b1b18]/15 px-4 py-2 text-sm font-medium disabled:opacity-50 dark:border-white/20"
                                        >
                                            Keep app
                                        </button>
                                        <span className="ml-3 text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                            Escape keeps it. Nothing is removed.
                                        </span>
                                    </>
                                )}
                            </Form>
                        )}
                    </section>
                )}

                {operation.canReconcile && (
                    <section className="mb-6 rounded-xl border border-[#e3b4a8] bg-[#fff8f5] p-5 dark:border-[#5a2f27] dark:bg-[#1d100d]">
                        <h2 className="text-base font-medium">This operation needs a check</h2>
                        <p className="mt-1 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            Check the actual state before trying anything else.
                        </p>
                        <Form
                            action={`/activity/${operation.operationKey}/reconciliations`}
                            method="post"
                            className="mt-4"
                        >
                            {({ processing }) => (
                                <>
                                    <input type="hidden" name="revision" value={operation.revision} />
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="rounded-md border border-[#1b1b18]/20 px-4 py-2 text-sm font-medium dark:border-white/20"
                                    >
                                        Check again
                                    </button>
                                </>
                            )}
                        </Form>
                    </section>
                )}

                {operation.canCancel && !finished && (
                    <Form action={`/activity/${operation.operationKey}/cancellations`} method="post" className="mb-8">
                        {({ processing }) => (
                            <>
                                <input type="hidden" name="revision" value={operation.revision} />
                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="text-sm font-medium text-[#7a2e1f] hover:underline disabled:opacity-50 dark:text-[#f0b9a9]"
                                >
                                    Cancel operation
                                </button>
                            </>
                        )}
                    </Form>
                )}

                <section className="rounded-xl border border-[#e3e3e0] dark:border-[#2a2a27]">
                    <h2 className="border-b border-[#e3e3e0] px-5 py-3 text-sm font-medium dark:border-[#2a2a27]">
                        History
                    </h2>
                    <ol className="divide-y divide-[#e3e3e0] dark:divide-[#2a2a27]">
                        {operation.events.map((event) => (
                            <li key={event.seq} className="flex items-center justify-between gap-4 px-5 py-2 text-xs">
                                <span>
                                    {event.event}
                                    <span className="text-[#706f6c] dark:text-[#a1a09a]">
                                        {' '}
                                        · {stateLabel(event.state)}
                                    </span>
                                </span>
                                <span className="tabular-nums text-[#706f6c] dark:text-[#a1a09a]">
                                    {new Date(event.recordedAt).toLocaleTimeString()}
                                </span>
                            </li>
                        ))}
                    </ol>
                </section>
            </div>
        </>
    );
}

export default Object.assign(ActivityShow, {
    layout: (page: ReactNode) => <ManagerLayout>{page}</ManagerLayout>,
});
