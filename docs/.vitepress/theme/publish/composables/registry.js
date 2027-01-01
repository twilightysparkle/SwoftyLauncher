import { ACCOUNT_API } from "../../site/api";
import { ApiError } from "../parts.js";

export const json = (body, method = "POST") => ({
  method,
  headers: { "Content-Type": "application/json" },
  body: JSON.stringify(body),
});

export function message(e) {
  if (e instanceof ApiError && e.status === 401) return "You're signed out. Sign in again to continue.";
  return e instanceof Error ? e.message : String(e);
}

export function useRegistry({ onSignedOut, onNotMember }) {
  function failure(path, status, statusText, body) {
    if (status === 401) onSignedOut();
    if (body?.code === "not_a_member") onNotMember(path);
    const error = new ApiError(status, body?.error ?? `The registry answered ${status} ${statusText}`.trim());
    error.body = body;
    return error;
  }

  async function call(path, init = {}) {
    let res;
    try {
      res = await fetch(ACCOUNT_API + path, { ...init, credentials: "include" });
    } catch {
      throw new ApiError(0, "Couldn't reach the addon registry.");
    }
    const body = res.status === 204 ? null : await res.json().catch(() => null);
    if (!res.ok) throw failure(path, res.status, res.statusText, body);
    return body;
  }

  function send(path, form, progress) {
    return new Promise((resolve, reject) => {
      const xhr = new XMLHttpRequest();
      xhr.open("POST", ACCOUNT_API + path);
      xhr.withCredentials = true;
      xhr.upload.onprogress = (event) => {
        if (event.lengthComputable && event.total) progress(Math.min(event.loaded / event.total, 0.999));
      };
      xhr.upload.onload = () => progress(1);
      xhr.onerror = () => reject(new ApiError(0, "Couldn't reach the addon registry."));
      xhr.onload = () => {
        let body = null;
        try {
          body = xhr.responseText ? JSON.parse(xhr.responseText) : null;
        } catch {
          body = null;
        }
        if (xhr.status >= 200 && xhr.status < 300) resolve(body);
        else reject(failure(path, xhr.status, xhr.statusText, body));
      };
      xhr.send(form);
    });
  }

  return { call, send };
}
