import { Head, Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import ManagerLayout from '../../layouts/ManagerLayout';

function IntakeError() {
    return (
        <>
            <Head title="Could not add file" />

            <div className="mx-auto max-w-3xl px-6 py-10 lg:px-10">
                <Link
                    href="/"
                    className="text-sm font-medium text-[#706f6c] hover:text-[#1b1b18] dark:text-[#a1a09a] dark:hover:text-[#ededec]"
                >
                    ← Applications
                </Link>

                <header className="mt-5 mb-8">
                    <h1 className="text-2xl font-semibold tracking-tight">Could not add file</h1>
                    <p className="mt-2 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                        The selection was not copied into the library. Choose a regular file and try again.
                    </p>
                </header>
            </div>
        </>
    );
}

export default Object.assign(IntakeError, {
    layout: (page: ReactNode) => <ManagerLayout>{page}</ManagerLayout>,
});
