import { Form, Head, Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import ManagerLayout from '../../layouts/ManagerLayout';
import type { OperationDetail } from '../../types/operation';

interface Props {
    operation: OperationDetail;
}

function stateLabel(state: string) {
    return state.replaceAll('_', ' ');
}

function ActivityShow({ operation }: Props) {
    const { review } = operation;
    const finished = ['succeeded', 'failed', 'cancelled'].includes(operation.state);

    return (
        <>
            <Head title={operation.label} />

            <div className="mx-auto max-w-3xl px-6 py-10 lg:px-10">
                <Link
                    href="/activity"
                    className="text-sm font-medium text-[#706f6c] hover:text-[#1b1b18] dark:text-[#a1a09a] dark:hover:text-[#ededec]"
                >
                    ← Activity
                </Link>

                <header className="mt-5 mb-8">
                    <h1 className="text-2xl font-semibold tracking-tight">{operation.label}</h1>
                    <p className="mt-2 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                        {operation.kind} · {stateLabel(operation.state)}
                        {operation.phase ? ` · ${operation.phase}` : ''}
                    </p>
                </header>

                {operation.progressPermille !== null && (
                    <div className="mb-6">
                        <div className="h-1.5 overflow-hidden rounded-full bg-[#e3e3e0] dark:bg-[#2a2a27]">
                            <div
                                className="h-full rounded-full bg-[#2563eb] dark:bg-[#7aa2ff]"
                                style={{ width: `${Math.min(100, Math.max(0, operation.progressPermille / 10))}%` }}
                            />
                        </div>
                    </div>
                )}

                {operation.failure && (
                    <div
                        role="alert"
                        className="mb-6 rounded-lg border border-[#e3b4a8] bg-[#fff4f0] p-4 text-sm text-[#7a2e1f] dark:border-[#5a2f27] dark:bg-[#22110d] dark:text-[#f0b9a9]"
                    >
                        {operation.failure.code}
                        {operation.failure.detail ? `: ${operation.failure.detail}` : ''}
                    </div>
                )}

                {operation.state === 'awaiting_choice' && review && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Choose an option</h2>
                        <p className="mt-1 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            The plan needs one choice before it can be reviewed.
                        </p>
                        <Form action={`/activity/${operation.operationKey}/choices`} method="post" className="mt-4">
                            {({ processing }) => (
                                <>
                                    <input type="hidden" name="revision" value={operation.revision} />
                                    <div className="flex flex-col gap-2">
                                        {review.choices.map((choice) => (
                                            <label
                                                key={choice}
                                                className="flex items-center gap-3 rounded-md border border-[#e3e3e0] px-3 py-2 text-sm dark:border-[#2a2a27]"
                                            >
                                                <input type="radio" name="choice_id" value={choice} required />
                                                {choice}
                                            </label>
                                        ))}
                                    </div>
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="mt-4 rounded-md bg-[#1b1b18] px-4 py-2 text-sm font-medium text-white disabled:opacity-50 dark:bg-[#ededec] dark:text-[#111110]"
                                    >
                                        Continue
                                    </button>
                                </>
                            )}
                        </Form>
                    </section>
                )}

                {operation.state === 'awaiting_review' && review && review.planDigest && (
                    <section className="mb-6 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                        <h2 className="text-base font-medium">Review the plan</h2>
                        <dl className="mt-3 grid grid-cols-[8rem_1fr] gap-y-1 text-sm">
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Kind</dt>
                            <dd>{review.kind}</dd>
                            <dt className="text-[#706f6c] dark:text-[#a1a09a]">Target</dt>
                            <dd>{review.marker}</dd>
                            {review.choice && (
                                <>
                                    <dt className="text-[#706f6c] dark:text-[#a1a09a]">Choice</dt>
                                    <dd>{review.choice}</dd>
                                </>
                            )}
                            {review.expiresAt && (
                                <>
                                    <dt className="text-[#706f6c] dark:text-[#a1a09a]">Expires</dt>
                                    <dd>{new Date(review.expiresAt).toLocaleTimeString()}</dd>
                                </>
                            )}
                        </dl>
                        <Form
                            action={`/activity/${operation.operationKey}/confirmations`}
                            method="post"
                            className="mt-4 flex flex-col gap-3"
                        >
                            {({ processing }) => (
                                <>
                                    <input type="hidden" name="revision" value={operation.revision} />
                                    <input type="hidden" name="plan_digest" value={review.planDigest} />
                                    {review.requiredAcknowledgements.map((acknowledgement) => (
                                        <label key={acknowledgement} className="flex items-center gap-3 text-sm">
                                            <input
                                                type="checkbox"
                                                name="acknowledgements[]"
                                                value={acknowledgement}
                                                required
                                            />
                                            {acknowledgement.replaceAll('_', ' ')}
                                        </label>
                                    ))}
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="rounded-md bg-[#1b1b18] px-4 py-2 text-sm font-medium text-white disabled:opacity-50 dark:bg-[#ededec] dark:text-[#111110]"
                                    >
                                        Confirm
                                    </button>
                                    <span className="text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                        Nothing runs until you confirm.
                                    </span>
                                </>
                            )}
                        </Form>
                    </section>
                )}

                {operation.canReconcile && (
                    <section className="mb-6 rounded-xl border border-[#e3b4a8] bg-[#fff8f5] p-5 dark:border-[#5a2f27] dark:bg-[#1d100d]">
                        <h2 className="text-base font-medium">This operation needs a check</h2>
                        <p className="mt-1 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            Check the actual state before trying anything else.
                        </p>
                        <Form
                            action={`/activity/${operation.operationKey}/reconciliations`}
                            method="post"
                            className="mt-4"
                        >
                            {({ processing }) => (
                                <>
                                    <input type="hidden" name="revision" value={operation.revision} />
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="rounded-md border border-[#1b1b18]/20 px-4 py-2 text-sm font-medium dark:border-white/20"
                                    >
                                        Check again
                                    </button>
                                </>
                            )}
                        </Form>
                    </section>
                )}

                {operation.canCancel && !finished && (
                    <Form action={`/activity/${operation.operationKey}/cancellations`} method="post" className="mb-8">
                        {({ processing }) => (
                            <>
                                <input type="hidden" name="revision" value={operation.revision} />
                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="text-sm font-medium text-[#7a2e1f] hover:underline disabled:opacity-50 dark:text-[#f0b9a9]"
                                >
                                    Cancel operation
                                </button>
                            </>
                        )}
                    </Form>
                )}

                <section className="rounded-xl border border-[#e3e3e0] dark:border-[#2a2a27]">
                    <h2 className="border-b border-[#e3e3e0] px-5 py-3 text-sm font-medium dark:border-[#2a2a27]">
                        History
                    </h2>
                    <ol className="divide-y divide-[#e3e3e0] dark:divide-[#2a2a27]">
                        {operation.events.map((event) => (
                            <li key={event.seq} className="flex items-center justify-between gap-4 px-5 py-2 text-xs">
                                <span>
                                    {event.event}
                                    <span className="text-[#706f6c] dark:text-[#a1a09a]">
                                        {' '}
                                        · {stateLabel(event.state)}
                                    </span>
                                </span>
                                <span className="tabular-nums text-[#706f6c] dark:text-[#a1a09a]">
                                    {new Date(event.recordedAt).toLocaleTimeString()}
                                </span>
                            </li>
                        ))}
                    </ol>
                </section>
            </div>
        </>
    );
}

export default Object.assign(ActivityShow, {
    layout: (page: ReactNode) => <ManagerLayout>{page}</ManagerLayout>,
});
