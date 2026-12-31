export interface UpdateView {
    status: string;
    freshness: string;
    reasonCode: string | null;
    lastErrorCode: string | null;
    checkedAt: string | null;
    verifiedAt: string | null;
    validUntil: string | null;
    candidateVersion: string | null;
    candidateSourceLabel: string | null;
    candidateArtifactPin: string | null;
    candidateDigest: string | null;
    canPlan: boolean;
}

export interface InstallationRow {
    installationKey: string;
    revision: number;
    appKey: string;
    name: string;
    provider: string;
    profile: string;
    version: string;
    sourceLabel: string;
    state: string;
    locationLabel: string;
    providerLocation: string;
    retainedDataLabel: string;
    iconUrl: string | null;
    problemCode: string | null;
    canOpen: boolean;
    canReveal: boolean;
    canRemove: boolean;
    canCheck: boolean;
    canAcceptChanges: boolean;
    canUpdateCheck: boolean;
    canSelectFile: boolean;
    canRemoveMissing: boolean;
    removalMode: 'remove' | 'missing_entry' | 'forget' | null;
    openUpdateKey: string | null;
    update: UpdateView;
}

export interface Paginator<T> {
    current_page: number;
    data: T[];
    last_page: number;
    per_page: number;
    total: number;
    from: number | null;
    to: number | null;
}
