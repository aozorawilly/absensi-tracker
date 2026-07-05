import { log } from "./log";

type ErrorKind = 'auth' | 'network' | 'fatal';

function classifyError(err: any): ErrorKind {
    const msg = String(err).toLowerCase();
    if (msg.includes('401') || msg.includes('unauthorized') || msg.includes('not authenticated'))
        return 'auth';
    if (msg.includes('timeout') || msg.includes('network') || msg.includes('failed to fetch')
        || msg.includes('dns') || msg.includes('connection'))
        return 'network';
    return 'fatal';
}

export async function fetchWithRetry<T>(
    fn: () => Promise<T>,
    opts: { maxRetries?: number; label?: string } = {}
): Promise<T> {
    const { maxRetries = 3, label = 'request' } = opts;

    for (let attempt = 1; attempt <= maxRetries; attempt++) {
        try {
            return await fn();
        } catch (err: any) {
            // NOTE: In Phase 4, we might receive structured AppError here. 
            // For now, we rely on string matching to classify.
            const kind = err?.kind ? err.kind : classifyError(err);
            log(`[Retry] ${label} attempt ${attempt}/${maxRetries} failed (${kind}): ${err}`);

            if (kind === 'auth') {
                // Token might have just been refreshed by Rust, so retry ONCE.
                if (attempt === 1) continue;
                throw err;
            }

            if (kind === 'fatal') {
                throw err;
            }

            // For network errors: retry with exponential backoff
            if (attempt < maxRetries) {
                const delay = 2000 * Math.pow(2, attempt - 1); // 2s, 4s, 8s
                await new Promise(r => setTimeout(r, delay));
            }
        }
    }
    throw new Error(`${label}: all ${maxRetries} retries exhausted`);
}
