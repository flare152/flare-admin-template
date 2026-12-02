import type { LoginOptions } from './admin';

interface CapInstance {
  solve(): Promise<{ success: boolean; token?: string }>;
  widget: HTMLElement;
}
declare global {
  interface Window {
    Cap?: new (options: { apiEndpoint: string }) => CapInstance;
    CAP_CUSTOM_WASM_URL?: string;
    CAP_SILENT?: boolean;
  }
}

let scriptLoad: Promise<void> | null = null;

/** Loads the widget script from the Cap instance itself, so no third-party host is involved. */
function loadCap(endpoint: URL): Promise<void> {
  if (window.Cap) return Promise.resolve();
  // shortcut: assumes a standalone Cap server serving /assets/widget.js; bundle cap-widget if the
  // deployment uses another layout.
  scriptLoad ??= new Promise<void>((resolve, reject) => {
    const script = document.createElement('script');
    script.src = new URL('../assets/widget.js', endpoint).href;
    script.async = true;
    script.onload = () => resolve();
    script.onerror = () => {
      scriptLoad = null;
      reject(new Error('cap unavailable'));
    };
    document.head.append(script);
  });
  return scriptLoad;
}

/** One proof per submission: `undefined` when the policy does not require verification. */
export async function solveCaptcha(captcha: LoginOptions['captcha']): Promise<string | undefined> {
  if (!captcha.required) return undefined;
  if (captcha.provider !== 'cap' || !captcha.api_endpoint) throw new Error('cap unavailable');
  const endpoint = new URL(captcha.api_endpoint, window.location.href);
  window.CAP_CUSTOM_WASM_URL = new URL('../assets/cap_wasm_bg.wasm', endpoint).href;
  window.CAP_SILENT = true;
  await loadCap(endpoint);
  if (!window.Cap) throw new Error('cap unavailable');
  const cap = new window.Cap({ apiEndpoint: endpoint.href });
  try {
    const result = await cap.solve();
    if (!result.success || !result.token) throw new Error('cap failed');
    return result.token;
  } finally {
    cap.widget.remove();
  }
}
