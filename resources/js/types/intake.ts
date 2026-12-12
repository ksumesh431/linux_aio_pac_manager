export interface IntakeItem {
    intakeKey: string;
    safeName: string;
    family: string;
    sizeBytes: number;
    sha256: string;
    providerAvailable: boolean;
    reasonCode: string | null;
    message: string;
}

export interface IntakeBatch {
    key: string;
    items: IntakeItem[];
}
