import { Form, Head } from '@inertiajs/react';
import { type ReactNode, useMemo } from 'react';

import ManagerLayout from '../../layouts/ManagerLayout';
import { requestKey } from '../../lib/request';

interface RecipeRow {
    recipeKey: string;
    pkgbase: string;
    version: string;
    outputs: string[];
    maintainer: string;
    status: string;
    snapshotSha256: string;
    snapshotBytes: number;
    depends: string[];
    sourceKey: string;
    sourceLabel: string;
    sourceRevision: number;
    generation: string;
}

interface Props {
    recipes: RecipeRow[];
}

function Recipes({ recipes }: Props) {
    const keys = useMemo(
        () => Object.fromEntries(recipes.map((recipe) => [recipe.recipeKey, requestKey()])),
        [recipes],
    );

    return (
        <>
            <Head title="Recipes" />

            <div className="mx-auto max-w-4xl px-6 py-10 lg:px-10">
                <header className="mb-8">
                    <h1 className="text-2xl font-semibold tracking-tight">AUR recipes</h1>
                    <p className="mt-2 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                        Recipe metadata only. Nothing is built or executed until you read every file, choose one split
                        output, acknowledge the exact recipe graph and confirm a disposable build.
                    </p>
                </header>

                {recipes.length === 0 ? (
                    <section className="rounded-xl border border-dashed border-[#d8d7d2] px-6 py-12 text-center dark:border-[#33332f]">
                        <h2 className="text-base font-medium">No recipes configured</h2>
                        <p className="mx-auto mt-2 max-w-sm text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            Add an AUR recipe source under Repositories, or drop an AUR snapshot for a one-off review.
                        </p>
                    </section>
                ) : (
                    <ul className="divide-y divide-[#e3e3e0] overflow-hidden rounded-xl border border-[#e3e3e0] dark:divide-[#2a2a27] dark:border-[#2a2a27]">
                        {recipes.map((recipe) => (
                            <li key={recipe.recipeKey} className="bg-white/60 px-5 py-4 dark:bg-[#161615]">
                                <div className="flex flex-wrap items-start justify-between gap-3">
                                    <div className="min-w-0">
                                        <p className="text-sm font-medium">
                                            {recipe.pkgbase} {recipe.version}
                                        </p>
                                        <p className="mt-1 break-all font-mono text-[11px] text-[#706f6c] dark:text-[#a1a09a]">
                                            outputs {recipe.outputs.join(', ')}
                                        </p>
                                        <p className="mt-1 text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                            {recipe.maintainer || 'unclaimed'} · {recipe.status} · {recipe.sourceLabel}
                                        </p>
                                        <p className="mt-1 break-all font-mono text-[11px] text-[#706f6c] dark:text-[#a1a09a]">
                                            snapshot {recipe.snapshotSha256.slice(0, 24)}… ·{' '}
                                            {Math.round(recipe.snapshotBytes / 1024)} KiB
                                        </p>
                                        <p className="mt-1 text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                            runtime deps{' '}
                                            {recipe.depends.length > 0 ? recipe.depends.join(', ') : 'none'}
                                        </p>
                                    </div>
                                    <span className="shrink-0 rounded-full bg-[#f3e8e4] px-2.5 py-1 text-xs font-medium text-[#7a2e1f] dark:bg-[#2a1712] dark:text-[#f0b9a9]">
                                        Manual review
                                    </span>
                                </div>
                                <Form action="/install-plans" method="post" className="mt-4">
                                    {({ processing }) => (
                                        <>
                                            <input type="hidden" name="request_key" value={keys[recipe.recipeKey]} />
                                            <input type="hidden" name="recipe_key" value={recipe.recipeKey} />
                                            <input type="hidden" name="generation" value={recipe.generation} />
                                            <input type="hidden" name="source_revision" value={recipe.sourceRevision} />
                                            <button
                                                type="submit"
                                                disabled={processing}
                                                className="rounded-md bg-[#1b1b18] px-4 py-2 text-sm font-medium text-white disabled:opacity-50 dark:bg-[#ededec] dark:text-[#111110]"
                                            >
                                                Review recipe…
                                            </button>
                                        </>
                                    )}
                                </Form>
                            </li>
                        ))}
                    </ul>
                )}
            </div>
        </>
    );
}

export default Object.assign(Recipes, {
    layout: (page: ReactNode) => <ManagerLayout>{page}</ManagerLayout>,
});
