import { Form, Head } from '@inertiajs/react';
import { type ReactNode, useMemo, useState } from 'react';

import ManagerLayout from '../../layouts/ManagerLayout';
import { requestKey } from '../../lib/request';

interface SourceDefinition {
    kind: string;
    profile: string;
    label: string;
    enabled: boolean;
    base_url: string;
    verification: { scheme: string; key_id: string; public_key: string };
    options: {
        index_path: string;
        suite: string;
        components: string[];
        architectures: string[];
        release: string;
        repo_id: string;
        repodata: string;
    };
}

interface SourceRow {
    publicKey: string;
    revision: number;
    label: string;
    kind: string;
    profile: string;
    enabled: boolean;
    managed: boolean;
    endpointLabel: string;
    fingerprint: string;
    trust: string;
    lastErrorCode: string | null;
    definition: SourceDefinition;
}

interface Props {
    sources: SourceRow[];
}

const fieldClass =
    'mt-1 w-full rounded-md border border-[#d8d7d2] bg-white px-3 py-2 text-sm dark:border-[#33332f] dark:bg-[#111110]';

function SourceFields({ definition }: { definition?: SourceDefinition }) {
    const [kind, setKind] = useState(definition?.kind ?? 'portable');
    const [aptProfile, setAptProfile] = useState(definition?.kind === 'apt' ? definition.profile : 'debian');
    const isApt = kind === 'apt';
    const isDnf = kind === 'dnf';
    const isPacman = kind === 'pacman';
    const isApk = kind === 'apk';
    const isXbps = kind === 'xbps';
    const isSlackware = kind === 'slackware';
    const isAur = kind === 'aur';
    const isUbuntu = aptProfile === 'ubuntu';
    return (
        <div className="grid gap-3 sm:grid-cols-2">
            <label className="text-sm">
                Kind
                <select
                    name="kind"
                    value={kind}
                    onChange={(event) => setKind(event.target.value)}
                    className={fieldClass}
                >
                    <option value="portable">Portable source</option>
                    <option value="apt">APT source (Debian or Ubuntu)</option>
                    <option value="dnf">Fedora DNF repository</option>
                    <option value="pacman">Arch pacman repository</option>
                    <option value="apk">Alpine apk repository</option>
                    <option value="xbps">Void XBPS repository</option>
                    <option value="slackware">Slackware release tree</option>
                    <option value="aur">AUR recipe source (metadata only)</option>
                </select>
            </label>
            <label className="text-sm">
                Label
                <input
                    name="label"
                    defaultValue={definition?.label ?? ''}
                    required
                    maxLength={96}
                    className={fieldClass}
                />
            </label>
            <label className="text-sm sm:col-span-2">
                {isApt
                    ? isUbuntu
                        ? 'HTTPS Ubuntu archive'
                        : 'HTTPS Debian mirror'
                    : isDnf
                      ? 'HTTPS Fedora repository'
                      : isPacman
                        ? 'HTTPS Arch mirror root'
                        : isApk
                          ? 'HTTPS Alpine mirror root'
                          : isXbps
                            ? 'HTTPS Void mirror root'
                            : isSlackware
                              ? 'HTTPS Slackware mirror root'
                              : isAur
                                ? 'HTTPS AUR metadata origin'
                                : 'Base URL'}
                <input
                    name="base_url"
                    type="url"
                    defaultValue={definition?.base_url ?? ''}
                    required
                    placeholder={
                        isApt
                            ? isUbuntu
                                ? 'https://archive.ubuntu.com/ubuntu/'
                                : 'https://deb.debian.org/debian/'
                            : isDnf
                              ? 'https://mirror.example/fedora/43/'
                              : 'https://example.com/portable/'
                    }
                    className={fieldClass}
                />
            </label>
            {isDnf ? (
                <>
                    <input type="hidden" name="profile" value="fedora" />
                    <label className="text-sm">
                        Release
                        <input
                            name="release"
                            defaultValue={definition?.kind === 'dnf' ? definition.options.release : '43'}
                            required
                            maxLength={16}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Repository ID
                        <input
                            name="repo_id"
                            defaultValue={definition?.kind === 'dnf' ? definition.options.repo_id : 'fedora'}
                            required
                            maxLength={64}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Key trust
                        <select
                            name="scheme"
                            defaultValue={definition?.verification.scheme === 'profile' ? 'profile' : 'pinned'}
                            className={fieldClass}
                        >
                            <option value="pinned">Explicitly pinned RPM key</option>
                            <option value="profile">Fedora profile key</option>
                        </select>
                    </label>
                    <label className="text-sm">
                        Key ID
                        <input
                            name="key_id"
                            defaultValue={definition?.verification.key_id ?? 'fedora'}
                            required
                            maxLength={64}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Architectures
                        <input
                            name="architectures"
                            defaultValue={definition?.options.architectures.join(' ') ?? 'x86_64'}
                            required
                            maxLength={128}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm sm:col-span-2">
                        RPM signing key (armored)
                        <textarea
                            name="public_key"
                            defaultValue={definition?.verification.public_key ?? ''}
                            required
                            rows={5}
                            className={`${fieldClass} font-mono`}
                        />
                    </label>
                </>
            ) : isApk ? (
                <>
                    <input type="hidden" name="profile" value="alpine" />
                    <label className="text-sm">
                        Branch
                        <input
                            name="release"
                            defaultValue={definition?.kind === 'apk' ? definition.options.release : 'v3.22'}
                            required
                            maxLength={32}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Component
                        <select
                            name="repo_id"
                            defaultValue={definition?.kind === 'apk' ? definition.options.repo_id : 'main'}
                            className={fieldClass}
                        >
                            <option value="main">main</option>
                            <option value="community">community</option>
                        </select>
                    </label>
                    <label className="text-sm">
                        Key trust
                        <select
                            name="scheme"
                            defaultValue={definition?.verification.scheme === 'profile' ? 'profile' : 'pinned'}
                            className={fieldClass}
                        >
                            <option value="pinned">Explicitly pinned Alpine key</option>
                            <option value="profile">Pinned Alpine 3.22 profile key</option>
                        </select>
                    </label>
                    <label className="text-sm">
                        Key ID
                        <input
                            name="key_id"
                            defaultValue={
                                definition?.verification.key_id ?? 'alpine-devel@lists.alpinelinux.org-6165ee59.rsa.pub'
                            }
                            required
                            maxLength={256}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Architecture
                        <input
                            name="architectures"
                            defaultValue={definition?.options.architectures.join(' ') ?? 'x86_64'}
                            required
                            maxLength={32}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm sm:col-span-2">
                        Alpine signing key (PEM)
                        <textarea
                            name="public_key"
                            defaultValue={definition?.verification.public_key ?? ''}
                            required
                            rows={5}
                            className={`${fieldClass} font-mono`}
                        />
                    </label>
                    <p className="text-xs text-[#706f6c] dark:text-[#a1a09a] sm:col-span-2">
                        Alpine packages are musl binaries and run only inside the pinned Alpine guest. The signed index
                        and each package signature are verified with the pinned RSA key.
                    </p>
                </>
            ) : isXbps ? (
                <>
                    <input type="hidden" name="profile" value="void" />
                    <label className="text-sm">
                        Release
                        <input
                            name="release"
                            defaultValue={definition?.kind === 'xbps' ? definition.options.release : 'current'}
                            required
                            maxLength={32}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Architecture
                        <input
                            name="architectures"
                            defaultValue={definition?.options.architectures.join(' ') ?? 'x86_64'}
                            required
                            maxLength={32}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Key trust
                        <select
                            name="scheme"
                            defaultValue={definition?.verification.scheme === 'profile' ? 'profile' : 'pinned'}
                            className={fieldClass}
                        >
                            <option value="pinned">Explicitly pinned Void key</option>
                            <option value="profile">Pinned Void profile key and repodata</option>
                        </select>
                    </label>
                    <label className="text-sm">
                        Key ID
                        <input
                            name="key_id"
                            defaultValue={definition?.verification.key_id ?? 'void-linux'}
                            required
                            maxLength={128}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm sm:col-span-2">
                        Repodata SHA-256 pin
                        <input
                            name="repodata"
                            defaultValue={definition?.options.repodata ?? ''}
                            required
                            minLength={64}
                            maxLength={64}
                            className={`${fieldClass} font-mono`}
                        />
                    </label>
                    <label className="text-sm sm:col-span-2">
                        Void signing key (PEM)
                        <textarea
                            name="public_key"
                            defaultValue={definition?.verification.public_key ?? ''}
                            required
                            rows={5}
                            className={`${fieldClass} font-mono`}
                        />
                    </label>
                    <p className="text-xs text-[#706f6c] dark:text-[#a1a09a] sm:col-span-2">
                        Void packages are glibc binaries and run only inside the pinned Void guest. The repodata SHA-256
                        and native package signatures are checked before apply.
                    </p>
                </>
            ) : isSlackware ? (
                <>
                    <input type="hidden" name="profile" value="slackware" />
                    <label className="text-sm">
                        Release
                        <input
                            name="release"
                            defaultValue={
                                definition?.kind === 'slackware' ? definition.options.release : 'slackware64-15.0'
                            }
                            required
                            maxLength={32}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Architecture
                        <input
                            name="architectures"
                            defaultValue={definition?.options.architectures.join(' ') ?? 'x86_64'}
                            required
                            maxLength={32}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Key trust
                        <select
                            name="scheme"
                            defaultValue={definition?.verification.scheme === 'profile' ? 'profile' : 'pinned'}
                            className={fieldClass}
                        >
                            <option value="pinned">Explicitly pinned release key</option>
                            <option value="profile">Pinned Slackware release key</option>
                        </select>
                    </label>
                    <label className="text-sm">
                        Key ID
                        <input
                            name="key_id"
                            defaultValue={definition?.verification.key_id ?? 'slackware-release'}
                            required
                            maxLength={128}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        CHECKSUMS.md5 SHA-256 pin
                        <input
                            name="repodata"
                            defaultValue={definition?.options.repodata ?? ''}
                            required
                            minLength={64}
                            maxLength={64}
                            className={`${fieldClass} font-mono`}
                        />
                    </label>
                    <label className="text-sm">
                        PACKAGES.TXT SHA-256 pin
                        <input
                            name="index_path"
                            defaultValue={definition?.options.index_path ?? ''}
                            required
                            minLength={64}
                            maxLength={64}
                            className={`${fieldClass} font-mono`}
                        />
                    </label>
                    <label className="text-sm sm:col-span-2">
                        Slackware release key (armored)
                        <textarea
                            name="public_key"
                            defaultValue={definition?.verification.public_key ?? ''}
                            required
                            rows={5}
                            className={`${fieldClass} font-mono`}
                        />
                    </label>
                    <p className="text-xs text-[#706f6c] dark:text-[#a1a09a] sm:col-span-2">
                        Slackware pkgtools has no dependency solver. Only the single reviewed package on the pinned
                        release tree is supported; hooks run only in the private guest after confirmation.
                    </p>
                </>
            ) : isAur ? (
                <>
                    <input type="hidden" name="profile" value="arch" />
                    <label className="text-sm">
                        Metadata path
                        <input
                            name="index_path"
                            defaultValue={definition?.kind === 'aur' ? definition.options.index_path : 'index.json'}
                            required
                            maxLength={1024}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Snapshot root
                        <input
                            name="release"
                            defaultValue={definition?.kind === 'aur' ? definition.options.release : 'snapshots'}
                            maxLength={1024}
                            className={fieldClass}
                        />
                    </label>
                    <p className="text-xs text-[#706f6c] dark:text-[#a1a09a] sm:col-span-2">
                        AUR is a recipe source, never a binary pacman mirror. Metadata sync never builds or executes a
                        recipe; every package is manual review only.
                    </p>
                </>
            ) : isPacman ? (
                <>
                    <input type="hidden" name="profile" value="arch" />
                    <label className="text-sm">
                        Snapshot label
                        <input
                            name="release"
                            defaultValue={definition?.kind === 'pacman' ? definition.options.release : 'rolling'}
                            required
                            maxLength={32}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Repository ID
                        <input
                            name="repo_id"
                            defaultValue={definition?.kind === 'pacman' ? definition.options.repo_id : 'extra'}
                            required
                            maxLength={64}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Key trust
                        <select
                            name="scheme"
                            defaultValue={definition?.verification.scheme === 'profile' ? 'profile' : 'pinned'}
                            className={fieldClass}
                        >
                            <option value="pinned">Explicitly pinned Arch key</option>
                            <option value="profile">Pinned Arch keyring profile key</option>
                        </select>
                    </label>
                    <label className="text-sm">
                        Key ID
                        <input
                            name="key_id"
                            defaultValue={definition?.verification.key_id ?? 'arch-fixture'}
                            required
                            maxLength={128}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Architecture
                        <input
                            name="architectures"
                            defaultValue={definition?.options.architectures.join(' ') ?? 'x86_64'}
                            required
                            maxLength={32}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm sm:col-span-2">
                        Arch signing key (armored)
                        <textarea
                            name="public_key"
                            defaultValue={definition?.verification.public_key ?? ''}
                            required
                            rows={5}
                            className={`${fieldClass} font-mono`}
                        />
                    </label>
                </>
            ) : isApt ? (
                <>
                    <label className="text-sm">
                        APT profile
                        <select
                            name="profile"
                            value={aptProfile}
                            onChange={(event) => setAptProfile(event.target.value)}
                            className={fieldClass}
                        >
                            <option value="debian">Debian · trixie (amd64)</option>
                            <option value="ubuntu">Ubuntu · 24.04 noble (amd64)</option>
                        </select>
                    </label>
                    <label className="text-sm">
                        Key trust
                        <select
                            name="scheme"
                            defaultValue={definition?.verification.scheme === 'pinned' ? 'pinned' : 'profile'}
                            className={fieldClass}
                        >
                            <option value="profile">Pinned archive key (profile fingerprint)</option>
                            <option value="pinned">Explicitly pinned source key</option>
                        </select>
                    </label>
                    <label className="text-sm">
                        Key ID
                        <input
                            key={`key-${aptProfile}`}
                            name="key_id"
                            defaultValue={
                                definition?.kind === 'apt' && definition.profile === aptProfile
                                    ? definition.verification.key_id
                                    : isUbuntu
                                      ? 'ubuntu-archive'
                                      : 'debian-archive'
                            }
                            required
                            maxLength={128}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Suite
                        <input
                            key={`suite-${aptProfile}`}
                            name="suite"
                            defaultValue={
                                definition?.kind === 'apt' && definition.profile === aptProfile
                                    ? definition.options.suite
                                    : isUbuntu
                                      ? 'noble'
                                      : 'trixie'
                            }
                            required
                            maxLength={64}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Components
                        <input
                            name="components"
                            defaultValue={definition?.options.components.join(' ') ?? 'main'}
                            required
                            maxLength={512}
                            placeholder="main"
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Architectures
                        <input
                            name="architectures"
                            defaultValue={definition?.options.architectures.join(' ') ?? 'amd64'}
                            required
                            maxLength={128}
                            placeholder="amd64"
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm sm:col-span-2">
                        Archive public key (armored)
                        <textarea
                            name="public_key"
                            defaultValue={definition?.verification.public_key ?? ''}
                            required
                            rows={5}
                            className={`${fieldClass} font-mono`}
                        />
                    </label>
                </>
            ) : (
                <>
                    <input type="hidden" name="profile" value="portable" />
                    <label className="text-sm">
                        Index path
                        <input
                            name="index_path"
                            defaultValue={definition?.options.index_path ?? 'index.json'}
                            required
                            maxLength={1024}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm">
                        Key ID
                        <input
                            name="key_id"
                            defaultValue={definition?.verification.key_id ?? ''}
                            required
                            maxLength={128}
                            className={fieldClass}
                        />
                    </label>
                    <label className="text-sm sm:col-span-2">
                        Ed25519 public key
                        <input
                            name="public_key"
                            defaultValue={definition?.verification.public_key ?? ''}
                            required
                            maxLength={256}
                            className={`${fieldClass} font-mono`}
                        />
                    </label>
                </>
            )}
            <label className="flex items-center gap-2 text-sm sm:col-span-2">
                <input type="checkbox" name="enabled" defaultChecked={definition?.enabled ?? false} />
                {isApt
                    ? 'Enabled (verifies the signed InRelease now; unchecked saves a draft offline)'
                    : isPacman
                      ? 'Enabled (verifies the signed Arch sync database now; unchecked saves a draft offline)'
                      : isApk
                        ? 'Enabled (verifies the signed Alpine index now; unchecked saves a draft offline)'
                        : isXbps
                          ? 'Enabled (verifies the pinned Void repodata now; unchecked saves a draft offline)'
                          : isSlackware
                            ? 'Enabled (verifies the signed Slackware release tree now; unchecked saves a draft offline)'
                            : isAur
                              ? 'Enabled (fetches bounded AUR recipe metadata now; unchecked saves a draft offline)'
                              : 'Enabled (verifies the signed index now; unchecked saves a draft offline)'}
            </label>
        </div>
    );
}

function Repositories({ sources }: Props) {
    const addKey = useMemo(() => requestKey(), []);
    const editKeys = useMemo(
        () => Object.fromEntries(sources.map((source) => [source.publicKey, requestKey()])),
        [sources],
    );
    const retireKeys = useMemo(
        () => Object.fromEntries(sources.map((source) => [source.publicKey, requestKey()])),
        [sources],
    );
    const refreshKeys = useMemo(
        () => Object.fromEntries(sources.map((source) => [source.publicKey, requestKey()])),
        [sources],
    );

    return (
        <>
            <Head title="Repositories" />

            <div className="mx-auto max-w-4xl px-6 py-10 lg:px-10">
                <header className="mb-8">
                    <h1 className="text-2xl font-semibold tracking-tight">Repositories</h1>
                    <p className="mt-2 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                        Signed portable, Debian/Ubuntu APT, Fedora DNF, Arch pacman and Alpine apk sources, plus AUR
                        recipe sources. Reviews and changes appear in Activity; installed applications are never removed
                        by a source edit.
                    </p>
                </header>

                <section className="mb-8 rounded-xl border border-[#e3e3e0] bg-white p-5 dark:border-[#2a2a27] dark:bg-[#161615]">
                    <h2 className="text-base font-medium">Add a source</h2>
                    <Form action="/repositories" method="post" className="mt-4 flex flex-col gap-4">
                        {({ processing }) => (
                            <>
                                <input type="hidden" name="request_key" value={addKey} />
                                <SourceFields />
                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="self-start rounded-md bg-[#1b1b18] px-4 py-2 text-sm font-medium text-white disabled:opacity-50 dark:bg-[#ededec] dark:text-[#111110]"
                                >
                                    Review source
                                </button>
                            </>
                        )}
                    </Form>
                </section>

                {sources.length === 0 ? (
                    <section className="rounded-xl border border-dashed border-[#d8d7d2] px-6 py-12 text-center dark:border-[#33332f]">
                        <h2 className="text-base font-medium">No sources configured</h2>
                        <p className="mx-auto mt-2 max-w-sm text-sm text-[#706f6c] dark:text-[#a1a09a]">
                            Add a signed portable index, APT mirror, Fedora DNF, Arch pacman or Alpine apk repository to
                            make applications available.
                        </p>
                    </section>
                ) : (
                    <ul className="divide-y divide-[#e3e3e0] overflow-hidden rounded-xl border border-[#e3e3e0] dark:divide-[#2a2a27] dark:border-[#2a2a27]">
                        {sources.map((source) => (
                            <li key={source.publicKey} className="bg-white/60 px-5 py-4 dark:bg-[#161615]">
                                <div className="flex flex-wrap items-start justify-between gap-3">
                                    <div className="min-w-0">
                                        <p className="text-sm font-medium">{source.label}</p>
                                        <p className="mt-0.5 break-all font-mono text-[11px] text-[#706f6c] dark:text-[#a1a09a]">
                                            {source.endpointLabel}
                                        </p>
                                        <p className="mt-1 text-xs text-[#706f6c] dark:text-[#a1a09a]">
                                            {source.kind} · {source.profile} · {source.trust} · revision{' '}
                                            {source.revision}
                                        </p>
                                        <p className="mt-1 break-all font-mono text-[11px] text-[#706f6c] dark:text-[#a1a09a]">
                                            key {source.fingerprint.slice(0, 24)}…
                                        </p>
                                        {source.lastErrorCode && (
                                            <p className="mt-1 text-xs text-[#7a2e1f] dark:text-[#f0b9a9]">
                                                Last error: {source.lastErrorCode}
                                            </p>
                                        )}
                                    </div>
                                    <span
                                        className={`shrink-0 rounded-full px-2.5 py-1 text-xs font-medium ${
                                            source.enabled
                                                ? 'bg-[#e8f0ff] text-[#1d4ed8] dark:bg-[#12203a] dark:text-[#9bbcff]'
                                                : 'bg-[#f3e8e4] text-[#7a2e1f] dark:bg-[#2a1712] dark:text-[#f0b9a9]'
                                        }`}
                                    >
                                        {source.enabled ? 'Enabled' : 'Not verified'}
                                    </span>
                                </div>

                                {source.enabled && (
                                    <Form
                                        action={`/repositories/${source.publicKey}/refreshes`}
                                        method="post"
                                        className="mt-4"
                                    >
                                        {({ processing }) => (
                                            <>
                                                <input
                                                    type="hidden"
                                                    name="request_key"
                                                    value={refreshKeys[source.publicKey]}
                                                />
                                                <input type="hidden" name="revision" value={source.revision} />
                                                <button
                                                    type="submit"
                                                    disabled={processing}
                                                    className="rounded-md border border-[#1b1b18]/15 px-3 py-1.5 text-xs font-medium disabled:opacity-50 dark:border-white/20"
                                                >
                                                    Refresh catalog…
                                                </button>
                                            </>
                                        )}
                                    </Form>
                                )}

                                <details className="mt-4">
                                    <summary className="cursor-pointer text-sm font-medium text-[#4b4b47] dark:text-[#c9c8c2]">
                                        Edit source
                                    </summary>
                                    <Form
                                        action={`/repositories/${source.publicKey}`}
                                        method="patch"
                                        className="mt-3 flex flex-col gap-4"
                                    >
                                        {({ processing }) => (
                                            <>
                                                <input
                                                    type="hidden"
                                                    name="request_key"
                                                    value={editKeys[source.publicKey]}
                                                />
                                                <input type="hidden" name="revision" value={source.revision} />
                                                <SourceFields definition={source.definition} />
                                                <button
                                                    type="submit"
                                                    disabled={processing}
                                                    className="self-start rounded-md border border-[#1b1b18]/15 px-4 py-2 text-sm font-medium disabled:opacity-50 dark:border-white/20"
                                                >
                                                    Review change
                                                </button>
                                            </>
                                        )}
                                    </Form>
                                    <Form
                                        action={`/repositories/${source.publicKey}`}
                                        method="delete"
                                        className="mt-4 border-t border-[#e3e3e0] pt-4 dark:border-[#2a2a27]"
                                    >
                                        {({ processing }) => (
                                            <>
                                                <input
                                                    type="hidden"
                                                    name="request_key"
                                                    value={retireKeys[source.publicKey]}
                                                />
                                                <input type="hidden" name="revision" value={source.revision} />
                                                <input type="hidden" name="label" value={source.label} />
                                                <button
                                                    type="submit"
                                                    disabled={processing}
                                                    className="text-sm font-medium text-[#7a2e1f] hover:underline disabled:opacity-50 dark:text-[#f0b9a9]"
                                                >
                                                    Retire source…
                                                </button>
                                            </>
                                        )}
                                    </Form>
                                </details>
                            </li>
                        ))}
                    </ul>
                )}

                <p className="mt-6 text-sm text-[#706f6c] dark:text-[#a1a09a]">
                    A disabled draft stays offline and unverified. Enabling fetches and verifies the signed index,
                    Debian InRelease, RPM package metadata or Arch sync database before the source can supply
                    applications.
                </p>
            </div>
        </>
    );
}

export default Object.assign(Repositories, {
    layout: (page: ReactNode) => <ManagerLayout>{page}</ManagerLayout>,
});
