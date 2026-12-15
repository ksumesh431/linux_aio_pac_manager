import { Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import type { SharedProps } from '../types/manager';

interface Props {
    children: ReactNode;
}

const navigation = [
    { href: '/', label: 'Discover' },
    { href: '/installed', label: 'Installed' },
    { href: '/repositories', label: 'Repositories' },
    { href: '/recipes', label: 'Recipes' },
    { href: '/activity', label: 'Activity' },
];

export default function ManagerLayout({ children }: Props) {
    const { props, url } = usePage<SharedProps>();
    const { manager } = props;
    const preview = manager?.mode === 'preview';
    const waiting = (manager?.activeCount ?? 0) + (manager?.attentionCount ?? 0);
    const status = preview
        ? 'Preview mode'
        : manager?.readiness === 'initializing'
          ? 'Starting…'
          : manager?.readiness === 'repair'
            ? 'Needs attention'
            : 'Desktop';

    return (
        <div className="flex min-h-screen bg-[#fdfcfa] text-[#1b1b18] dark:bg-[#0b0b0a] dark:text-[#ededec]">
            <aside className="flex w-44 shrink-0 flex-col border-r border-[#e3e3e0] bg-white/70 p-3 lg:w-52 lg:p-4 dark:border-[#2a2a27] dark:bg-[#121211]">
                <div className="mb-6 px-2 pt-1">
                    <p className="text-sm font-semibold tracking-tight">AIO PAC Manager</p>
                    <p className="mt-1 text-xs text-[#706f6c] dark:text-[#a1a09a]">{status}</p>
                </div>

                <nav aria-label="Main" className="flex flex-col gap-1">
                    {navigation.map((item) => {
                        const active = item.href === url || (item.href === '/' && url.startsWith('/intake'));
                        return (
                            <Link
                                key={item.href}
                                href={item.href}
                                aria-current={active ? 'page' : undefined}
                                className={`flex items-center justify-between rounded-md px-3 py-2 text-sm font-medium transition-colors ${
                                    active
                                        ? 'bg-[#1b1b18] text-white dark:bg-[#ededec] dark:text-[#111110]'
                                        : 'text-[#4b4b47] hover:bg-[#1b1b18]/5 dark:text-[#c9c8c2] dark:hover:bg-white/10'
                                }`}
                            >
                                <span>{item.label}</span>
                                {item.href === '/activity' && waiting > 0 && (
                                    <span
                                        aria-label={`${waiting} operations in activity`}
                                        className="rounded-full bg-[#2563eb] px-2 py-0.5 text-[10px] font-semibold text-white dark:bg-[#7aa2ff] dark:text-[#111110]"
                                    >
                                        {waiting}
                                    </span>
                                )}
                            </Link>
                        );
                    })}
                </nav>

                <a
                    href="/diagnostics"
                    className="mt-6 rounded-md px-3 py-2 text-xs font-medium text-[#4b4b47] hover:bg-[#1b1b18]/5 dark:text-[#c9c8c2] dark:hover:bg-white/10"
                >
                    Diagnostics
                </a>

                <p className="mt-auto px-2 pt-6 text-xs leading-relaxed text-[#706f6c] dark:text-[#a1a09a]">
                    {preview ? 'Installation is only available in the desktop app.' : 'No sources connected yet.'}
                </p>
            </aside>

            <main className="min-w-0 flex-1">
                {typeof props.status === 'string' && props.status.length > 0 && (
                    <div
                        role="status"
                        className="border-b border-[#e3e3e0] bg-white px-6 py-3 text-sm text-[#4b4b47] lg:px-10 dark:border-[#2a2a27] dark:bg-[#161615] dark:text-[#c9c8c2]"
                    >
                        {props.status}
                    </div>
                )}
                {children}
            </main>
        </div>
    );
}
