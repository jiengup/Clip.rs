import { host, nativeComponent } from "nsh";

export type Kind = "text" | "image";
export type Filter = "all" | Kind;
export type CopyFormat = "png";

export interface ClipSummary {
  id: string;
  kind: Kind;
  preview: string;
  savedAt: number;
}

export interface ClipDetail extends ClipSummary {
  text?: string;
  width?: number;
  height?: number;
}

export interface Page {
  items: ClipSummary[];
  nextBeforeID?: string;
  version: number;
}

export interface Settings {
  keyboardAutoCapture: boolean;
  appAutoCapture: boolean;
}

export interface Status {
  message: string;
  level: "info" | "error";
}

const ClipboardPasteButton = nativeComponent("ClipboardPasteButton", { props: [] });

const ClipboardImage = nativeComponent<{ clipID: string; thumbnail: boolean }>(
  "ClipboardImage",
  { props: ["clipID", "thumbnail"] },
);

export { ClipboardImage, ClipboardPasteButton };

async function call<T extends object>(name: string, payload: object = {}): Promise<T> {
  const result = await host.call<T & { error?: { message: string } }>(name, payload);
  if (result.error) throw new Error(result.error.message);
  return result;
}

export const clipboard = {
  list: (filter: Filter, query: string, beforeID?: string) =>
    call<Page>("history.list", { filter, query, limit: 30, ...(beforeID ? { beforeID } : {}) }),
  detail: (id: string) => call<ClipDetail>("history.detail", { id }),
  copy: (id: string, format?: CopyFormat) =>
    call("history.copy", format ? { id, format } : { id }),
  remove: (id: string) => call("history.delete", { id }),
  clear: () => call("history.clear"),
  readSettings: () => call<Settings>("settings.read"),
  updateSettings: (settings: Partial<Settings>) => call<Settings>("settings.update", settings),
  openSettings: () => call("app.openSettings"),
};

export function errorStatus(error: unknown): Status {
  return {
    level: "error",
    message: error instanceof Error ? error.message : "操作未完成，请重试。",
  };
}
