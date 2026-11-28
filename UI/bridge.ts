import { host, nativeComponent } from "nsh";

export type Kind = "text" | "image";
export type Filter = "all" | Kind;
export type CopyFormat = "png";

export interface ClipSummary {
  id: string;
  kind: Kind;
  preview: string;
  savedAt: number;
  title?: string;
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

export interface SnippetSummary {
  id: string;
  title: string;
  preview: string;
  kind?: Kind;
}

export interface SnippetCollection {
  id: string;
  name: string;
  icon?: string;
}

export interface Snippet {
  id: string;
  title: string;
  text: string;
  collectionId?: string;
  kind?: Kind;
}

export type HistoryScope = "all" | "day" | "week" | "month" | "year";

export interface HistoryRetention {
  maxRecords?: number;
  maxDays?: number;
}

export interface HistoryUsage {
  scope: HistoryScope;
  count: number;
  bytes: number;
}

export interface HistoryManagement {
  retention: HistoryRetention;
  stats: HistoryUsage[];
  allocatedBytes: number;
}

export interface CloudStatus {
  enabled: boolean;
  phase: "off" | "syncing" | "synced" | "failed";
  message: string;
}

export interface Settings {
  keyboardAutoCapture: boolean;
  appAutoCapture: boolean;
}

export interface Permissions {
  keyboardFullAccess: boolean | null;
  pasteFromOtherApps: boolean | null;
}

export interface CollectionStorage {
  count: number;
  bytes: number;
  collections: { id: string; name: string; count: number; bytes: number }[];
}

export interface Status {
  message: string;
  level: "info" | "error";
}

const ClipboardPasteButton = nativeComponent("ClipboardPasteButton", { props: [] });

const ClipboardImage = nativeComponent<{ clipID: string; thumbnail: boolean; snippet?: boolean }>(
  "ClipboardImage",
  { props: ["clipID", "thumbnail", "snippet"] },
);

export const CollectionIcon = nativeComponent<{ icon: string; tint?: "label" | "secondary" | "white" | "blue" }>(
  "CollectionIcon", { props: ["icon", "tint"] },
);
export { ClipboardImage, ClipboardPasteButton };

export const hasNativeUI = host.params.nativeUI === true;

export interface MenuChoice {
  id: string;
  label: string;
  icon?: string;
  selected?: boolean;
}

export const NativeMenuButton = nativeComponent<{
  icon?: string;
  label: string;
  items?: MenuChoice[];
  title?: string;
  disabled?: boolean;
}, { select: { id: string } }>("NativeMenuButton", {
  props: ["icon", "label", "items", "title", "disabled"], events: ["select"],
});

export const NativeSegments = nativeComponent<
  { labels: string[]; index: number }, { select: { index: number } }
>("NativeSegments", { props: ["labels", "index"], events: ["select"] });

export const NativeTabBar = nativeComponent<
  { tabs: { label: string; icon: string }[]; index: number }, { select: { index: number } }
>("NativeTabBar", { props: ["tabs", "index"], events: ["select"] });

export const NativeSwitch = nativeComponent<
  { checked: boolean; label: string; disabled: boolean }, { change: { checked: boolean } }
>("NativeSwitch", { props: ["checked", "label", "disabled"], events: ["change"] });

export const NativeSelectableText = nativeComponent<{ body: string }>(
  "NativeSelectableText", { props: ["body"] },
);

export const NativeHistoryList = nativeComponent<{
  items: ClipSummary[];
  hasMore: boolean;
  loading: boolean;
}, {
  action: { id: string; action: "open" | "edit" | "add" | "delete" };
  more: Record<string, never>;
  refresh: Record<string, never>;
}>("NativeHistoryList", { props: ["items", "hasMore", "loading"], events: ["action", "more", "refresh"] });

async function call<T extends object>(name: string, payload: object = {}): Promise<T> {
  const result = await host.call<T & { error?: { message: string } }>(name, payload);
  if (result.error) throw new Error(result.error.message);
  return result;
}

export const clipboard = {
  list: (filter: Filter, query: string, beforeID?: string) =>
    call<Page>("history.list", { filter, query, limit: 30, ...(beforeID ? { beforeID } : {}) }),
  detail: (id: string) => call<ClipDetail>("history.detail", { id }),
  edit: (id: string, title: string, text?: string) => call("history.edit", { id, title, text }),
  addToCollection: (id: string, collectionId: string) => call("history.addToCollection", { id, collectionId }),
  copy: (id: string, format?: CopyFormat) =>
    call("history.copy", format ? { id, format } : { id }),
  remove: (id: string) => call("history.delete", { id }),
  historyManagement: () => call<HistoryManagement>("history.management"),
  setRetention: (retention: HistoryRetention) => call("history.retention", retention),
  cleanHistory: (scope: HistoryScope) => call("history.clean", { scope }),
  clear: () => call("history.clear"),
  collections: () => call<{ items: SnippetCollection[] }>("collections.list"),
  collectionStorage: () => call<CollectionStorage>("collections.storage"),
  collectionSymbols: () => call<{ names: string[] }>("collections.symbols"),
  clearCollection: (group: string) => call("collections.clear", { group }),
  saveCollection: ({ id, name, icon }: SnippetCollection) =>
    call("collections.save", { ...(id ? { id } : {}), name, icon: icon?.trim() || "folder" }),
  deleteCollection: (id: string) => call("collections.delete", { id }),
  snippets: (before?: string, collectionId?: string, query?: string) =>
    call<{ items: SnippetSummary[]; next?: string }>("snippets.list", {
      ...(before ? { before } : {}), ...(collectionId ? { collectionId } : {}),
      ...(query?.trim() ? { query: query.trim() } : {}),
    }),
  snippet: (id: string) => call<Snippet>("snippets.detail", { id }),
  copySnippet: (id: string) => call("snippets.copy", { id }),
  saveSnippet: ({ id, title, text, collectionId }: Snippet) =>
    call("snippets.save", { ...(id ? { id } : {}), ...(collectionId ? { collectionId } : {}), title, text }),
  deleteSnippet: (id: string) => call("snippets.delete", { id }),
  cloudStatus: () => call<CloudStatus>("cloud.read"),
  setCloudEnabled: (enabled: boolean) => call<CloudStatus>("cloud.update", { enabled }),
  readSettings: () => call<Settings>("settings.read"),
  updateSettings: (settings: Partial<Settings>) => call<Settings>("settings.update", settings),
  openSettings: () => call("app.openSettings"),
  readPermissions: () => call<Permissions>("permissions.read"),
  openPermission: (permission: "keyboard" | "paste") => call("permissions.open", { permission }),
};

export function errorStatus(error: unknown): Status {
  return {
    level: "error",
    message: error instanceof Error ? error.message : "操作未完成，请重试。",
  };
}
