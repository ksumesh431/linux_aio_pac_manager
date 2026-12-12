export interface OperationFailure {
    code: string;
    detail?: string | null;
}

export interface OperationRow {
    operationKey: string;
    revision: number;
    kind: string;
    label: string;
    state: string;
    phase: string | null;
    progressPermille: number | null;
    canCancel: boolean;
    canReconcile: boolean;
    updatedAt: string;
    failure: OperationFailure | null;
}

export interface OperationEventRow {
    seq: number;
    event: string;
    state: string;
    phase: string | null;
    recordedAt: string;
}

export interface OperationReview {
    planDigest: string;
    expiresAt: string | null;
    marker: string;
    kind: string;
    choice: string | null;
    choices: string[];
    requiredAcknowledgements: string[];
}

export interface OperationDetail extends OperationRow {
    review: OperationReview | null;
    choices: string[];
    events: OperationEventRow[];
}
