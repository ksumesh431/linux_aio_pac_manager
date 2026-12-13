import { Form, Head, Link } from '@inertiajs/react';
import { type ReactNode, useMemo } from 'react';

import ManagerLayout from '../../layouts/ManagerLayout';
import { requestKey } from '../../lib/request';
import type { IntakeBatch } from '../../types/intake';

interface Props {
    batch: IntakeBatch;
}

const familyLabels: Record<string, string> = {
    appimage: 'AppImage',
    tar: 'Portable archive',
    xbps: 'Void Linux (XBPS)',
    slackware: 'Slackware',
    pacman: 'Arch package',
    aur: 'AUR source archive',
    apk: 'Alpine package',
    deb: 'Debian package',
    rpm: 'RPM package',
    flatpak: 'Flatpak bundle',
    flatpakref: 'Flatpak reference',
    flatpakrepo: 'Flatpak repository',
};

function familyLabel(family: string) {
    return familyLabels[family] ?? family;
}

function formatBytes(bytes: number) {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
}

function IntakePreview({ batch }: Props) {
    const keys = useMemo(
        () => Object.fromEntries(batch.items.map((item) => [item.intakeKey, requestKey()])),
        [batch.key],
    );

    return (
        <>
            <Head title="Inspect files" />

            <div className="mx-auto max-w-3xl px-6 py-10 lg:px-10">
                <Link
                    href="/"
                    className="text-sm font-medium text-[#706f6c] hover:text-[#1b1b18] dark:text-[#a1a09a] dark:hover:text-[#ededec]"
                >
                    ← Applications
                </Link>

                <header className="mt-5 mb-8">
                    <h1 className="text-2xl font-semibold tracking-tight">Inspect files</h1>
                    <p className="mt-2 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                        Files were copied to private staging and inspected. Nothing has been installed.
                    </p>
                </header>

                <ul className="divide-y divide-[#e3e3e0] overflow-hidden rounded-xl border border-[#e3e3e0] dark:divide-[#2a2a27] dark:border-[#2a2a27]">
                    {batch.items.map((item) => {
                        const recognized = item.family !== 'unknown';
                        const canInstall =
                            (item.family === 'appimage' ||
                                item.family === 'tar' ||
                                item.family === 'deb' ||
                                item.family === 'rpm') &&
                            item.providerAvailable;
                        const canReviewFlatpak =
                            (item.family === 'flatpak' ||
                                item.family === 'flatpakref' ||
                                item.family === 'flatpakrepo') &&
                            item.providerAvailable;
                        return (
                            <li key={item.intakeKey} className="bg-white/60 px-5 py-4 dark:bg-[#161615]">
                                <div className="flex items-start justify-between gap-4">
                                    <div className="min-w-0">
                                        <p className="truncate text-sm font-medium">{item.safeName}</p>
                                        <p className="mt-0.5 text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                            {recognized ? familyLabel(item.family) : 'unknown'} ·{' '}
                                            {formatBytes(item.sizeBytes)}
                                        </p>
                                    </div>
                                    <span
                                        className={`shrink-0 rounded-full px-2.5 py-1 text-xs font-medium ${
                                            recognized
                                                ? 'bg-[#e8f0ff] text-[#1d4ed8] dark:bg-[#12203a] dark:text-[#9bbcff]'
                                                : 'bg-[#f3e8e4] text-[#7a2e1f] dark:bg-[#2a1712] dark:text-[#f0b9a9]'
                                        }`}
                                    >
                                        {canInstall || canReviewFlatpak
                                            ? 'Ready to review'
                                            : recognized
                                              ? 'Recognized'
                                              : 'Unsupported'}
                                    </span>
                                </div>
                                <p className="mt-3 text-sm text-[#4b4b47] dark:text-[#c9c8c2]">{item.message}</p>
                                {item.sha256 && (
                                    <p className="mt-2 font-mono text-[11px] text-[#706f6c] dark:text-[#a1a09a]">
                                        sha256 {item.sha256.slice(0, 16)}…
                                    </p>
                                )}
                                {canReviewFlatpak && (
                                    <Form
                                        action={`/intake/${batch.key}/flatpak`}
                                        method="post"
                                        className="mt-4 flex items-center gap-3"
                                    >
                                        {({ processing }) => (
                                            <>
                                                <input type="hidden" name="request_key" value={keys[item.intakeKey]} />
                                                <input type="hidden" name="intake_key" value={item.intakeKey} />
                                                <button
                                                    type="submit"
                                                    disabled={processing}
                                                    className="rounded-md bg-[#1b1b18] px-4 py-2 text-sm font-medium text-white disabled:opacity-50 dark:bg-[#ededec] dark:text-[#111110]"
                                                >
                                                    {item.family === 'flatpak' ? 'Review install…' : 'Review remote…'}
                                                </button>
                                                <span className="text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                                    A fresh review is required before any transaction.
                                                </span>
                                            </>
                                        )}
                                    </Form>
                                )}
                                {canInstall && (
                                    <Form
                                        action={`/intake/${batch.key}/installations`}
                                        method="post"
                                        className="mt-4 flex items-center gap-3"
                                    >
                                        {({ processing }) => (
                                            <>
                                                <input type="hidden" name="request_key" value={keys[item.intakeKey]} />
                                                <input type="hidden" name="intake_key" value={item.intakeKey} />
                                                <button
                                                    type="submit"
                                                    disabled={processing}
                                                    className="rounded-md bg-[#1b1b18] px-4 py-2 text-sm font-medium text-white disabled:opacity-50 dark:bg-[#ededec] dark:text-[#111110]"
                                                >
                                                    Install…
                                                </button>
                                                <span className="text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                                    Review the plan before anything is copied.
                                                </span>
                                            </>
                                        )}
                                    </Form>
                                )}
                            </li>
                        );
                    })}
                </ul>

                <p className="mt-6 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                    AppImage, tar, Flatpak and Debian package installation are available now. Other formats keep their
                    preview only until their provider lands.
                </p>
            </div>
        </>
    );
}

export default Object.assign(IntakePreview, {
    layout: (page: ReactNode) => <ManagerLayout>{page}</ManagerLayout>,
});
