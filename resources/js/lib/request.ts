/**
 * A fresh action ID for one submit. Reuse it only when retrying the same action.
 */
export function requestKey(): string {
    const bytes = new Uint8Array(16);
    crypto.getRandomValues(bytes);
    return Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
}
