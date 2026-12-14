import { router } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import { type CatalogFilters, catalogParams } from '../lib/catalog';

interface Props {
    query: string | null;
    sourceKey: string | null;
    showSources: boolean;
    catalogRevision: number;
    onBusyChange?: (busy: boolean) => void;
}

const DEBOUNCE_MS = 150;

export default function SearchBox({ query, sourceKey, showSources, catalogRevision, onBusyChange }: Props) {
    const [value, setValue] = useState(query ?? '');
    const [busy, setBusyState] = useState(false);
    const valueRef = useRef(value);
    const queryRef = useRef(query ?? '');
    const busyRef = useRef(false);
    const composingRef = useRef(false);
    const timerRef = useRef<number | null>(null);
    const cancelRef = useRef<VoidFunction | null>(null);
    const sequenceRef = useRef(0);
    const inputRef = useRef<HTMLInputElement | null>(null);

    const setBusy = (next: boolean) => {
        if (busyRef.current === next) return;
        busyRef.current = next;
        setBusyState(next);
        onBusyChange?.(next);
    };

    const clearTimer = () => {
        if (timerRef.current !== null) {
            window.clearTimeout(timerRef.current);
            timerRef.current = null;
        }
    };

    const cancelActive = () => {
        const cancel = cancelRef.current;
        cancelRef.current = null;
        if (cancel) {
            cancel();
        }
    };

    const filtersFor = (nextQuery: string): CatalogFilters => ({
        q: nextQuery || null,
        sourceKey,
        showSources,
    });

    const go = (nextValue: string, replace: boolean, force = false) => {
        const trimmed = nextValue.trim();
        if (!force && trimmed === queryRef.current) {
            setBusy(false);
            return;
        }
        clearTimer();
        cancelActive();
        const requestId = ++sequenceRef.current;
        setBusy(true);
        router.get('/', catalogParams(filtersFor(trimmed), catalogRevision, 1), {
            replace,
            preserveScroll: true,
            preserveState: true,
            onCancelToken: (token) => {
                if (requestId === sequenceRef.current) {
                    cancelRef.current = () => token.cancel();
                } else {
                    token.cancel();
                }
            },
            onFinish: () => {
                if (requestId === sequenceRef.current) {
                    cancelRef.current = null;
                    setBusy(false);
                }
            },
            onCancel: () => {
                if (requestId === sequenceRef.current) {
                    cancelRef.current = null;
                    setBusy(false);
                }
            },
        });
    };

    const schedule = (nextValue: string) => {
        clearTimer();
        cancelActive();
        sequenceRef.current += 1;
        if (nextValue.trim() === queryRef.current) {
            setBusy(false);
            return;
        }
        setBusy(true);
        timerRef.current = window.setTimeout(() => {
            timerRef.current = null;
            go(nextValue, true);
        }, DEBOUNCE_MS);
    };

    const updateValue = (nextValue: string) => {
        valueRef.current = nextValue;
        setValue(nextValue);
        if (composingRef.current) {
            return;
        }
        schedule(nextValue);
    };

    const clearQuery = () => {
        clearTimer();
        cancelActive();
        sequenceRef.current += 1;
        valueRef.current = '';
        setValue('');
        if (queryRef.current === '' && query === null) {
            setBusy(false);
            return;
        }
        go('', true, true);
    };

    useEffect(() => {
        const next = query ?? '';
        if (queryRef.current !== next) {
            queryRef.current = next;
            if (!composingRef.current) {
                valueRef.current = next;
                setValue(next);
            }
        }
    }, [query]);

    useEffect(() => {
        const onKeyDown = (event: KeyboardEvent) => {
            if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === 'f') {
                event.preventDefault();
                inputRef.current?.focus();
                inputRef.current?.select();
                return;
            }
            if (event.key === 'Escape' && !event.altKey && !event.ctrlKey && !event.metaKey) {
                if (document.querySelector('[role="dialog"][aria-modal="true"], dialog[open]')) {
                    return;
                }
                if (document.activeElement === inputRef.current || valueRef.current.length > 0 || queryRef.current) {
                    event.preventDefault();
                    clearQuery();
                }
            }
        };
        window.addEventListener('keydown', onKeyDown);
        return () => window.removeEventListener('keydown', onKeyDown);
    });

    useEffect(
        () => () => {
            clearTimer();
            cancelActive();
        },
        [],
    );

    return (
        <form
            role="search"
            aria-busy={busy}
            onSubmit={(event) => {
                event.preventDefault();
                go(valueRef.current, false, true);
            }}
            className="flex flex-wrap items-end gap-2"
        >
            <label className="min-w-0 flex-1 text-sm">
                <span className="flex items-center justify-between gap-2">
                    <span>Search applications</span>
                    <span id="catalog-search-hint" className="text-xs text-[#706f6c] dark:text-[#a1a09a]">
                        Ctrl+F to focus
                    </span>
                </span>
                <input
                    ref={inputRef}
                    id="catalog-search"
                    name="q"
                    type="text"
                    inputMode="search"
                    enterKeyHint="search"
                    value={value}
                    onChange={(event) => updateValue(event.currentTarget.value)}
                    onCompositionStart={() => {
                        composingRef.current = true;
                        clearTimer();
                        cancelActive();
                        sequenceRef.current += 1;
                        setBusy(false);
                    }}
                    onCompositionEnd={(event) => {
                        composingRef.current = false;
                        updateValue(event.currentTarget.value);
                    }}
                    maxLength={128}
                    autoComplete="off"
                    spellCheck={false}
                    aria-describedby="catalog-search-hint"
                    className="mt-1 w-full rounded-md border border-[#d8d7d2] bg-white px-3 py-2 text-sm dark:border-[#33332f] dark:bg-[#111110]"
                />
            </label>
            <button
                type="submit"
                className="rounded-md bg-[#1b1b18] px-4 py-2 text-sm font-medium text-white dark:bg-[#ededec] dark:text-[#111110]"
            >
                Search
            </button>
            {value.length > 0 && (
                <button
                    type="button"
                    onClick={clearQuery}
                    className="rounded-md border border-[#1b1b18]/15 px-4 py-2 text-sm font-medium dark:border-white/20"
                >
                    Clear
                </button>
            )}
            <span role="status" aria-live="polite" className="min-w-20 text-xs text-[#706f6c] dark:text-[#a1a09a]">
                {busy ? 'Searching…' : ''}
            </span>
        </form>
    );
}
