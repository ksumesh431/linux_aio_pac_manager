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

export interface InstallPlan {
    installationKey: string;
    operationKey: string;
    intakeKey: string;
    provider: string;
    profile: string;
    nativeId: string;
    version: string;
    arch: string;
    channel: string;
    displayName: string;
    sourceLabel: string;
    sourceSha256: string;
    sourceSize: number;
    imageKind: string;
    metadataSource: string;
    hasIcon: boolean;
    locationLabel: string;
    effects: string[];
    warnings: string[];
}

export interface RemovePlan {
    installationKey: string;
    operationKey: string;
    mode: string;
    revision: number;
    displayName: string;
    provider: string;
    profile: string;
    version: string;
    locationLabel: string;
    retainedDataLabel: string;
    exports: string[];
    effects: string[];
    warnings: string[];
}

export interface TarPlan {
    installationKey: string;
    operationKey: string;
    intakeKey: string;
    provider: string;
    profile: string;
    nativeId: string;
    version: string;
    arch: string;
    channel: string;
    displayName: string;
    sourceLabel: string;
    sourceSha256: string;
    sourceSize: number;
    compression: string;
    wrapper: string | null;
    entry: string | null;
    workingDir: string | null;
    choices: string[];
    entryCount: number;
    expandedBytes: number;
    inventoryDigest: string;
    hasIcon: boolean;
    locationLabel: string;
    effects: string[];
    warnings: string[];
}

export interface FlatpakPlan {
    installationKey: string;
    operationKey: string;
    intakeKey: string | null;
    remote: string;
    reference: string;
    nativeId: string;
    arch: string;
    branch: string;
    commit: string;
    displayName: string;
    originLabel: string;
    locationLabel: string;
    bundle: boolean;
    resolvedRefs: string[];
    downloadBytes: number;
    installedBytes: number;
    sourceKey: string | null;
    sourceRevision: number | null;
    effects: string[];
    warnings: string[];
}

export interface DebPlan {
    mode?: string;
    installationKey: string;
    operationKey: string;
    intakeKey: string;
    provider: string;
    profile: string;
    targetId: string;
    targetRevision: string;
    nativeId: string;
    version: string;
    arch: string;
    channel: string;
    displayName: string;
    sourceLabel: string;
    sourceSha256: string;
    sourceSize: number;
    trust: string;
    sourceKey: string | null;
    sourceRevision: number | null;
    offerKey: string | null;
    declaredDependencies: string[];
    resolved: string[];
    installedBytes: number;
    entryId: string;
    executable: string[];
    runtimeReference: string;
    runtimeDigest: string;
    locationLabel: string;
    effects: string[];
    warnings: string[];
}

export interface RpmPlan {
    mode?: string;
    installationKey: string;
    operationKey: string;
    intakeKey: string;
    provider: string;
    profile: string;
    targetId: string;
    targetRevision: string;
    nativeId: string;
    version: string;
    arch: string;
    nevra: string;
    channel: string;
    displayName: string;
    sourceLabel: string;
    sourceSha256: string;
    sourceSize: number;
    trust: string;
    sourceKey: string | null;
    sourceRevision: number | null;
    offerKey: string | null;
    declaredDependencies: string[];
    resolved: string[];
    installedBytes: number;
    entryId: string;
    executable: string[];
    runtimeReference: string;
    runtimeDigest: string;
    locationLabel: string;
    effects: string[];
    warnings: string[];
}

export interface PacmanTarget {
    name: string;
    version: string;
    filename: string;
    repo: string;
}

export interface PacmanPlan {
    mode?: string;
    installationKey: string;
    operationKey: string;
    intakeKey: string;
    provider: string;
    profile: string;
    targetId: string;
    targetRevision: string;
    nativeId: string;
    version: string;
    arch: string;
    packageName: string;
    channel: string;
    displayName: string;
    sourceLabel: string;
    sourceSha256: string;
    sourceSize: number;
    trust: string;
    metadataTrust: string;
    sourceKey: string | null;
    sourceRevision: number | null;
    offerKey: string | null;
    offerGeneration: string | null;
    declaredDependencies: string[];
    resolved: PacmanTarget[];
    installedBytes: number;
    entryId: string;
    executable: string[];
    runtimeReference: string;
    runtimeDigest: string;
    locationLabel: string;
    snapshot: string;
    snapshotDigest: string;
    effects: string[];
    warnings: string[];
}

export interface ApkTarget {
    name: string;
    version: string;
    arch: string;
    filename: string;
}

export interface ApkPlan {
    installationKey: string;
    operationKey: string;
    intakeKey: string;
    provider: string;
    profile: string;
    targetId: string;
    targetRevision: string;
    nativeId: string;
    version: string;
    arch: string;
    packageName: string;
    channel: string;
    displayName: string;
    sourceLabel: string;
    sourceSha256: string;
    sourceSize: number;
    trust: string;
    metadataTrust: string;
    sourceKey: string | null;
    sourceRevision: number | null;
    offerKey: string | null;
    offerGeneration: string | null;
    declaredDependencies: string[];
    resolved: ApkTarget[];
    installedBytes: number;
    entryId: string;
    executable: string[];
    runtimeReference: string;
    runtimeDigest: string;
    locationLabel: string;
    snapshot: string;
    snapshotDigest: string;
    effects: string[];
    warnings: string[];
}

export interface XbpsTarget {
    name: string;
    version: string;
    arch: string;
    filename: string;
}

export interface XbpsPlan {
    installationKey: string;
    operationKey: string;
    intakeKey: string;
    provider: string;
    profile: string;
    targetId: string;
    targetRevision: string;
    nativeId: string;
    version: string;
    arch: string;
    packageName: string;
    channel: string;
    displayName: string;
    sourceLabel: string;
    sourceSha256: string;
    sourceSize: number;
    trust: string;
    metadataTrust: string;
    sourceKey: string | null;
    sourceRevision: number | null;
    offerKey: string | null;
    offerGeneration: string | null;
    declaredDependencies: string[];
    resolved: XbpsTarget[];
    installedBytes: number;
    entryId: string;
    executable: string[];
    runtimeReference: string;
    runtimeDigest: string;
    locationLabel: string;
    snapshot: string;
    snapshotDigest: string;
    effects: string[];
    warnings: string[];
}

export interface SlackTarget {
    name: string;
    version: string;
    arch: string;
    build: string;
    filename: string;
}

export interface SlackScript {
    name: string;
    sha256: string;
}

export interface SlackPlan {
    installationKey: string;
    operationKey: string;
    intakeKey: string;
    provider: string;
    profile: string;
    targetId: string;
    targetRevision: string;
    nativeId: string;
    version: string;
    arch: string;
    build: string;
    packageName: string;
    channel: string;
    displayName: string;
    sourceLabel: string;
    sourceSha256: string;
    sourceSize: number;
    trust: string;
    metadataTrust: string;
    sourceKey: string | null;
    sourceRevision: number | null;
    offerKey: string | null;
    offerGeneration: string | null;
    declaredDependencies: string[];
    scripts: SlackScript[];
    interpreter: string | null;
    files: string[];
    resolved: SlackTarget[];
    installedBytes: number;
    entryId: string;
    executable: string[];
    runtimeReference: string;
    runtimeDigest: string;
    locationLabel: string;
    snapshot: string;
    snapshotDigest: string;
    effects: string[];
    warnings: string[];
}

export interface RecipeFile {
    path: string;
    sha256: string;
    size: number;
    text: string | null;
}

export interface RecipeSource {
    name: string;
    checksum: string;
}

export interface RecipePlan {
    installationKey: string;
    operationKey: string;
    recipeKey: string | null;
    intakeKey: string | null;
    sourceKey: string | null;
    sourceRevision: number | null;
    generation: string | null;
    pkgbase: string;
    version: string;
    outputs: string[];
    selectedOutput: string | null;
    arch: string;
    maintainer: string;
    status: string;
    files: RecipeFile[];
    sources: RecipeSource[];
    depends: string[];
    makedepends: string[];
    checkdepends: string[];
    officialDependencies: string[];
    aurDependencies: string[];
    snapshotSha256: string;
    graphDigest: string;
    builderImage: string;
    builderDigest: string;
    memoryLimitMb: number;
    cpus: number;
    pidsLimit: number;
    buildTimeoutSeconds: number;
    effects: string[];
    warnings: string[];
}

export interface CheckPlan {
    installationKey: string;
    revision: number;
    displayName: string;
    provider: string;
    profile: string;
    status: string;
    problemCode: string | null;
    missingExports: string[];
    effects: string[];
    warnings: string[];
    mode: string | null;
}

export interface SourceDefinition {
    kind: string;
    profile: string;
    label: string;
    enabled: boolean;
    base_url: string;
    verification: { scheme: string; key_id: string; public_key: string };
    options: { index_path: string };
}

export interface SourceSummary {
    publicKey: string;
    kind: string;
    profile: string;
    label: string;
    enabled: boolean;
    managed: boolean;
    retired: boolean;
    revision: number;
    endpointLabel: string;
    fingerprint: string;
    trust: string;
    lastErrorCode: string | null;
}

export interface CatalogSyncPlan {
    sourceKey: string;
    sourceRevision: number;
    label: string;
    effects: string[];
    warnings: string[];
}

export interface DirectorySyncPlan {
    endpoint: string;
    sequence: number | null;
    checkedAt: string | null;
    expiresAt: string | null;
    effects: string[];
    warnings: string[];
}

export interface SourceChangePlan {
    action: string;
    sourceKey: string | null;
    expectedRevision: number | null;
    definition: SourceDefinition | null;
    current: SourceSummary | null;
    label: string;
    endpointLabel: string;
    fingerprint: string;
    enabled: boolean;
    effects: string[];
    warnings: string[];
}

export interface SelectionCandidateEvidence {
    offerKey: string;
    sourceKey: string;
    provider: string;
    profile: string;
    version: string;
    arch: string;
    channel: string;
    state: string;
    reasonCodes: string[];
    estimatedMs: number | null;
    knownMissingBytes: number | null;
    cached: boolean;
    sampleCount: number;
}

export interface SelectionEvidence {
    policy: string;
    catalogRevision: number;
    chosenAppKey: string;
    chosenOfferKey: string;
    chosenGeneration: string;
    chosenSourceKey: string;
    chosenSourceLabel: string;
    chosenSourceRevision: number;
    chosenProvider: string;
    chosenProfile: string;
    chosenVersion: string;
    chosenArch: string;
    chosenChannel: string;
    chosenArtifactPin: string;
    chosenDisplayName: string;
    measuredAt: string;
    candidateCount: number;
    eligibleCount: number;
    measuredOriginCount: number;
    probeBytes: number;
    cacheFlag: boolean;
    usedRecentMeasurements: boolean;
    comparison: string;
    reasonCode: string;
    explanation: string;
    candidates: SelectionCandidateEvidence[];
}

export interface UpdateCheckTarget {
    installationKey: string;
    revision: number;
    name: string;
    provider: string;
    profile: string;
    version: string;
    sourceLabel: string;
}

export interface UpdateCheckPlan {
    targets: UpdateCheckTarget[];
    targetCount: number;
    effects: string[];
    warnings: string[];
}

export interface UpdatePlan {
    installationKey: string;
    displayName: string;
    provider: string;
    profile: string;
    sourceLabel: string;
    currentVersion: string;
    candidateVersion: string;
    currentPin: string;
    candidatePin: string;
    retainedDataLabel: string;
    details: {
        permissionChanges: string[];
        dependencyChanges: string[];
        downloadBytes: number | null;
        diskBytes: number | null;
    };
    effects: string[];
    warnings: string[];
}

export interface UpdateCheckResult {
    installationKey: string;
    revision: number;
    name: string;
    provider: string;
    profile: string;
    currentVersion: string;
    status: string;
    reasonCode: string | null;
    candidateVersion: string | null;
    sourceLabel: string | null;
    checkedAt: string;
}

export interface OperationReview {
    planDigest: string;
    expiresAt: string | null;
    marker: string;
    kind: string;
    choice: string | null;
    choices: string[];
    requiredAcknowledgements: string[];
    install: InstallPlan | null;
    tar: TarPlan | null;
    flatpak: FlatpakPlan | null;
    deb: DebPlan | null;
    dnf: RpmPlan | null;
    pacman: PacmanPlan | null;
    apk: ApkPlan | null;
    xbps: XbpsPlan | null;
    slackware: SlackPlan | null;
    recipe: RecipePlan | null;
    removal: RemovePlan | null;
    check: CheckPlan | null;
    source: SourceChangePlan | null;
    catalog: CatalogSyncPlan | null;
    directory: DirectorySyncPlan | null;
    selection: SelectionEvidence | null;
    updateCheck: UpdateCheckPlan | null;
    update: UpdatePlan | null;
}

export interface InstallationAction {
    installationKey: string;
    revision: number;
    name: string;
    state: string;
    problemCode: string | null;
    canOpen: boolean;
    canReveal: boolean;
    canRemove: boolean;
    canCheck: boolean;
    canAcceptChanges: boolean;
    canRemoveMissing: boolean;
    removalMode: 'remove' | 'missing_entry' | 'forget' | null;
}

export interface OperationDetail extends OperationRow {
    review: OperationReview | null;
    choices: string[];
    install: InstallPlan | null;
    tar: TarPlan | null;
    flatpak: FlatpakPlan | null;
    deb: DebPlan | null;
    dnf: RpmPlan | null;
    pacman: PacmanPlan | null;
    apk: ApkPlan | null;
    xbps: XbpsPlan | null;
    slackware: SlackPlan | null;
    recipe: RecipePlan | null;
    removal: RemovePlan | null;
    check: CheckPlan | null;
    source: SourceChangePlan | null;
    catalog: CatalogSyncPlan | null;
    directory: DirectorySyncPlan | null;
    selection: SelectionEvidence | null;
    updateCheck: UpdateCheckPlan | null;
    update: UpdatePlan | null;
    updateResults: UpdateCheckResult[];
    installation: InstallationAction | null;
    events: OperationEventRow[];
}
