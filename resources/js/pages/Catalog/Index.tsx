import { Form, Head, usePage } from '@inertiajs/react';
import { useEffect, useState } from 'react';
import type { ReactNode } from 'react';

import ManagerLayout from '../../layouts/ManagerLayout';
import type { SharedProps } from '../../types/manager';

function Catalog() {
    const { props } = usePage<SharedProps>();
    const preview = props.manager?.mode === 'preview';
    const [dragging, setDragging] = useState(false);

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
                        <Form action="/file-selections" method="post" className="mt-4">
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
                    </section>
                )}

                <section className="rounded-xl border border-dashed border-[#d8d7d2] px-6 py-12 text-center dark:border-[#33332f]">
                    <h2 className="text-base font-medium">Your library is empty</h2>
                    <p className="mx-auto mt-2 max-w-sm text-sm text-[#706f6c] dark:text-[#a1a09a]">
                        Applications you install will appear here.
                    </p>
                </section>
            </div>
        </>
    );
}

export default Object.assign(Catalog, {
    layout: (page: ReactNode) => <ManagerLayout>{page}</ManagerLayout>,
});
