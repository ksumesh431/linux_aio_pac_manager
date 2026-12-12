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
    canRemoveMissing: boolean;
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
