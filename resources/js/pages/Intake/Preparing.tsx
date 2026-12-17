import { Head } from '@inertiajs/react';
import type { ReactNode } from 'react';

import ManagerLayout from '../../layouts/ManagerLayout';

function Preparing() {
    return (
        <>
            <Head title="Preparing file" />
            <div className="mx-auto max-w-3xl px-6 py-10 lg:px-10">
                <header className="mt-5 mb-8">
                    <h1 className="text-2xl font-semibold tracking-tight">Preparing file…</h1>
                    <p className="mt-2 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                        Inspecting the selected file. Nothing has been installed or changed.
                    </p>
                </header>
                <div
                    role="status"
                    className="flex items-center gap-3 rounded-xl border border-[#e3e3e0] bg-white/60 px-5 py-4 text-sm dark:border-[#2a2a27] dark:bg-[#161615]"
                >
                    <span className="h-4 w-4 animate-spin rounded-full border-2 border-[#1b1b18]/20 border-t-[#1b1b18] dark:border-white/20 dark:border-t-white" />
                    Reading package metadata…
                </div>
            </div>
        </>
    );
}

export default Object.assign(Preparing, {
    layout: (page: ReactNode) => <ManagerLayout>{page}</ManagerLayout>,
});
