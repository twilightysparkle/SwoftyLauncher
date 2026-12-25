const trim = (url: string) => url.replace(/\/+$/, "");

export const PUBLIC_API = trim(import.meta.env.VITE_PUBLIC_API ?? "https://api.f1.swofty.net");
export const ACCOUNT_API = trim(import.meta.env.VITE_ACCOUNT_API ?? "https://publish.launcher.swofty.net");

export class ApiError extends Error {
  constructor(
    public status: number,
    message: string,
    public body: any = null,
  ) {
    super(message);
  }
}

async function send(url: string, init: RequestInit) {
  let res: Response;
  try {
    res = await fetch(url, init);
  } catch {
    throw new ApiError(0, "Couldn't reach the server. Check your connection and try again.");
  }
  const body = res.status === 204 ? null : await res.json().catch(() => null);
  if (!res.ok) throw new ApiError(res.status, body?.error ?? `The server answered ${res.status}.`, body);
  return body;
}

const kept = new Map<string, { at: number; body: Promise<any> }>();
const KEEP_MS = 30_000;

export function read<T = any>(path: string): Promise<T> {
  const found = kept.get(path);
  if (found && Date.now() - found.at < KEEP_MS) return found.body;
  const body = send(`${PUBLIC_API}${path}`, {});
  kept.set(path, { at: Date.now(), body });
  body.catch(() => kept.delete(path));
  return body;
}

export function account<T = any>(path: string, init: RequestInit = {}): Promise<T> {
  return send(`${ACCOUNT_API}${path}`, { ...init, credentials: "include" });
}

export const json = (body: unknown): RequestInit => ({
  method: "POST",
  headers: { "Content-Type": "application/json" },
  body: JSON.stringify(body),
});
