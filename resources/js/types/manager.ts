export type ManagerMode = 'desktop' | 'preview';
export type Readiness = 'initializing' | 'ready' | 'repair';

export interface Capability {
    provider: string;
    profile: string;
    available: boolean;
    reasonCode?: string;
}

export interface Manager {
    mode: ManagerMode;
    readiness: Readiness;
    capabilities: Capability[];
    activeCount: number;
    attentionCount: number;
    connection?: 'unknown' | 'online' | 'offline' | 'metered';
}

export interface SharedProps {
    name: string;
    status?: string | null;
    manager: Manager;
    [key: string]: unknown;
}
