import { Head, Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import ManagerLayout from '../../layouts/ManagerLayout';
import type { InstallationRow, Paginator } from '../../types/installation';

interface Props {
    installations: Paginator<InstallationRow>;
}

function Installed({ installations }: Props) {
    const rows = installations.data;

    return (
        <>
            <Head title="Installed" />

            <div className="mx-auto max-w-4xl px-6 py-10 lg:px-10">
                <header className="mb-8">
                    <h1 className="text-2xl font-semibold tracking-tight">Installed</h1>
                    <p className="mt-2 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                        Applications managed by AIO PAC Manager.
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
                            <li
                                key={row.installationKey}
                                className="flex items-center gap-4 bg-white/60 px-5 py-4 dark:bg-[#161615]"
                            >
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
                                </div>
                                <p className="hidden shrink-0 text-xs text-[#706f6c] sm:block dark:text-[#a1a09a]">
                                    {row.locationLabel}
                                </p>
                            </li>
                        ))}
                    </ul>
                )}

                {installations.last_page > 1 && (
                    <nav aria-label="Pagination" className="mt-6 flex items-center justify-between text-sm">
                        {installations.current_page > 1 ? (
                            <Link
                                href={`/installed?page=${installations.current_page - 1}`}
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
                                href={`/installed?page=${installations.current_page + 1}`}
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
        </>
    );
}

export default Object.assign(Installed, {
    layout: (page: ReactNode) => <ManagerLayout>{page}</ManagerLayout>,
});
