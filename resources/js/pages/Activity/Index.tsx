import { Head, Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import ManagerLayout from '../../layouts/ManagerLayout';
import type { Paginator } from '../../types/installation';
import type { OperationRow } from '../../types/operation';

interface Props {
    operations: Paginator<OperationRow>;
}

function stateLabel(state: string) {
    return state.replaceAll('_', ' ');
}

function Activity({ operations }: Props) {
    const rows = operations.data;

    return (
        <>
            <Head title="Activity" />

            <div className="mx-auto max-w-4xl px-6 py-10 lg:px-10">
                <header className="mb-8">
                    <h1 className="text-2xl font-semibold tracking-tight">Activity</h1>
                    <p className="mt-2 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                        Review, cancel, and recover package operations.
                    </p>
                </header>

                {rows.length === 0 ? (
                    <section className="rounded-xl border border-dashed border-[#d8d7d2] px-6 py-12 text-center dark:border-[#33332f]">
                        <h2 className="text-base font-medium">No activity yet</h2>
                        <p className="mx-auto mt-2 max-w-sm text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            Package operations will appear here while they run.
                        </p>
                    </section>
                ) : (
                    <ul className="divide-y divide-[#e3e3e0] overflow-hidden rounded-xl border border-[#e3e3e0] dark:divide-[#2a2a27] dark:border-[#2a2a27]">
                        {rows.map((row) => (
                            <li key={row.operationKey} className="bg-white/60 dark:bg-[#161615]">
                                <Link
                                    href={`/activity/${row.operationKey}`}
                                    className="flex items-center gap-4 px-5 py-4 hover:bg-[#1b1b18]/5 dark:hover:bg-white/5"
                                >
                                    <div className="min-w-0 flex-1">
                                        <p className="truncate text-sm font-medium">{row.label}</p>
                                        <p className="mt-0.5 text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                            {row.kind} · {stateLabel(row.state)}
                                            {row.phase ? ` · ${row.phase}` : ''}
                                        </p>
                                    </div>
                                    {row.progressPermille !== null && (
                                        <span className="text-xs tabular-nums text-[#706f6c] dark:text-[#a1a09a]">
                                            {Math.round(row.progressPermille / 10)}%
                                        </span>
                                    )}
                                </Link>
                            </li>
                        ))}
                    </ul>
                )}

                {operations.last_page > 1 && (
                    <nav aria-label="Pagination" className="mt-6 flex items-center justify-between text-sm">
                        {operations.current_page > 1 ? (
                            <Link
                                href={`/activity?page=${operations.current_page - 1}`}
                                preserveScroll
                                className="rounded-md px-3 py-2 font-medium text-[#4b4b47] hover:bg-[#1b1b18]/5 dark:text-[#c9c8c2] dark:hover:bg-white/10"
                            >
                                Previous
                            </Link>
                        ) : (
                            <span />
                        )}
                        <span className="text-xs text-[#706f6c] dark:text-[#a1a09a]">
                            Page {operations.current_page} of {operations.last_page}
                        </span>
                        {operations.current_page < operations.last_page ? (
                            <Link
                                href={`/activity?page=${operations.current_page + 1}`}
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

export default Object.assign(Activity, {
    layout: (page: ReactNode) => <ManagerLayout>{page}</ManagerLayout>,
});
