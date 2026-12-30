interface Props {
    label: string;
    page: number;
    perPage: number;
    hasNext: boolean;
    onPage: (page: number) => void;
}

const BUTTON =
    'rounded-md border border-[#1b1b18]/15 px-3 py-1.5 font-medium aria-disabled:opacity-40 dark:border-white/20';

export default function Pager({ label, page, perPage, hasNext, onPage }: Props) {
    if (page <= 1 && !hasNext) return null;
    // aria-disabled keeps keyboard focus on the button at the first and last page.
    return (
        <nav className="mt-6 flex items-center justify-between text-sm" aria-label={label}>
            <button
                type="button"
                aria-disabled={page <= 1}
                onClick={() => page > 1 && onPage(page - 1)}
                className={BUTTON}
            >
                Previous
            </button>
            <span className="text-[#706f6c] dark:text-[#a1a09a]">
                Page {page} · {perPage} per page
            </span>
            <button
                type="button"
                aria-disabled={!hasNext}
                onClick={() => hasNext && onPage(page + 1)}
                className={BUTTON}
            >
                Next
            </button>
        </nav>
    );
}
