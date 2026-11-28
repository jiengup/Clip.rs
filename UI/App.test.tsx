import { expect, open, test } from "nsh/test";
import type { ClipSummary, Settings } from "./bridge";

const first: ClipSummary = {
  id: "2",
  kind: "text",
  preview: "第一条记录",
  savedAt: 1_790_000_000_000,
};

test("searches history and copies the selected record", async () => {
  const app = await open("./App.tsx", {
    host: {
      handlers: {
        "history.list": ({ query }: { query: string }) => ({
          version: 1,
          items: first.preview.includes(query) ? [first] : [],
        }),
        "history.detail": { ...first, text: "这是第一条记录的完整内容。" },
        "history.copy": { version: 1 },
      },
    },
  });

  await app.waitFor("第一条记录");
  await app.type("id:history-search", "找不到的词");
  await app.waitFor("没有匹配的条目");
  await app.clear("id:history-search");
  await app.waitFor("第一条记录");
  await app.press("第一条记录");
  await app.waitFor("这是第一条记录的完整内容。");
  await app.press("id:copy-item");
  await app.waitFor("已复制。");

  expect(app.host.calls().filter(({ name }) => name === "history.copy")).toEqual([
    { name: "history.copy", data: { id: "2" } },
  ]);
});

test("requires confirmation before clearing history", async () => {
  const settings: Settings = { keyboardAutoCapture: false, appAutoCapture: false };
  const app = await open("./App.tsx", {
    host: {
      handlers: {
        "history.list": { version: 1, items: [] },
        "cloud.read": { enabled: false, phase: "off", message: "仅存储在此设备。" },
        "settings.read": settings,
        "permissions.read": { keyboardFullAccess: null, pasteFromOtherApps: null },
        "collections.storage": { count: 0, bytes: 0, collections: [] },
        "history.clear": { version: 1 },
        "history.management": {
          retention: {}, stats: [{ scope: "all", count: 2, bytes: 78 }], allocatedBytes: 100,
        },
      },
    },
  });

  await app.press("id:open-settings");
  await app.waitFor("切到键盘时收录");
  await app.press("id:storage-history");
  await app.press("id:clear-history");
  expect(app.host.calls().filter(({ name }) => name === "history.clear")).toHaveLength(0);

  app.onDialog(() => "删除");
  await app.press("id:clear-history");
  await app.waitFor("历史已清空。");
  expect(app.host.calls().filter(({ name }) => name === "history.clear")).toHaveLength(1);
});

test("loads earlier clipboard history using the cursor", async () => {
  const older: ClipSummary = { ...first, id: "1", preview: "较早的记录" };
  const app = await open("./App.tsx", {
    host: {
      handlers: {
        "history.list": ({ beforeID }: { beforeID?: string }) => beforeID
          ? { version: 1, items: [older] }
          : { version: 1, items: [first], nextBeforeID: first.id },
      },
    },
  });

  await app.waitFor("第一条记录");
  if (app.shows("加载更早的记录")) {
    await app.press("加载更早的记录");
  }
  await app.waitFor("较早的记录");
  expect(app.texts()).toContain("第一条记录");
  expect(app.host.calls().filter(({ name }) => name === "history.list")).toEqual([
    { name: "history.list", data: { filter: "all", query: "", limit: 30 } },
    { name: "history.list", data: { filter: "all", query: "", limit: 30, beforeID: "2" } },
  ]);
});

test("refreshes after a native capture and displays the save result", async () => {
  let version = 0;
  const app = await open("./App.tsx", {
    host: {
      handlers: {
        "history.list": () => ({ version, items: version ? [first] : [] }),
      },
    },
  });

  await app.waitFor("剪贴板历史为空");
  version = 1;
  await app.host.send("history.changed", { version });
  await app.host.send("capture.status", { level: "info", message: "已保存 1 条记录。" });
  await app.waitFor("第一条记录");
  expect(app.texts()).toContain("已保存 1 条记录。");
});

test("saves custom text with an optional title", async () => {
  let saved: { title: string; text: string } | undefined;
  const app = await open("./App.tsx", {
    host: {
      handlers: {
        "history.list": { version: 0, items: [] },
        "collections.list": { items: [] },
        "snippets.list": () => ({
          items: saved ? [{ id: "1", title: saved.title, preview: saved.text }] : [],
        }),
        "snippets.save": (input: { title: string; text: string }) => {
          saved = input;
          return { version: 1 };
        },
      },
    },
  });

  await app.press("集合");
  await app.waitFor("全部内容");
  expect(app.host.calls().filter(({ name }) => name === "snippets.list")).toEqual([]);
  await app.press("id:collections-add");
  await app.press("添加常用文本");
  await app.type("标题", "预约");
  await app.type("正文", "请确认时间");
  await app.press("保存");
  await app.press("全部内容");
  await app.waitFor("请确认时间");
  expect(saved).toEqual({ title: "预约", text: "请确认时间" });
});

test("creates a collection with an emoji and adds text to it", async () => {
  let collection: { id: string; name: string; icon: string } | undefined;
  const app = await open("./App.tsx", {
    host: {
      handlers: {
        "history.list": { version: 0, items: [] },
        "collections.list": () => ({ items: collection ? [collection] : [] }),
        "collections.save": ({ name, icon }: { name: string; icon: string }) => {
          collection = { id: "7", name, icon };
          return { version: 1 };
        },
        "snippets.list": { items: [] },
        "snippets.save": { version: 2 },
      },
    },
  });
  await app.press("集合");
  await app.press("全部内容");
  await app.press("id:collections-add");
  await app.press("添加集合");
  await app.type("名称", "工作");
  await app.type("自定义图标", "🌿");
  await app.press("保存");
  await app.press("id:collections-back");
  await app.waitFor("工作");
  expect(collection?.icon).toEqual("🌿");
  await app.press("id:collections-add");
  await app.press("添加常用文本");
  await app.type("正文", "会议纪要");
  await app.press("id:snippet-collection");
  await app.press("工作");
  await app.press("保存");
  expect(app.host.calls().filter(({ name }) => name === "snippets.save")).toEqual([
    { name: "snippets.save", data: { collectionId: "7", title: "", text: "会议纪要" } },
  ]);
});

test("configures retention limits and cleans only the selected age scope", async () => {
  let retention: { maxRecords?: number; maxDays?: number } = {};
  let oldRows = 3;
  const app = await open("./App.tsx", {
    host: {
      handlers: {
        "history.list": { version: 1, items: [] },
        "cloud.read": { enabled: false, phase: "off", message: "仅存储在此设备。" },
        "settings.read": { keyboardAutoCapture: false, appAutoCapture: false },
        "permissions.read": { keyboardFullAccess: null, pasteFromOtherApps: null },
        "collections.storage": { count: 0, bytes: 0, collections: [] },
        "history.management": () => ({
          retention, allocatedBytes: 32768,
          stats: [{ scope: "week", count: oldRows, bytes: oldRows * 1024 }],
        }),
        "history.retention": (input: typeof retention) => {
          retention = input;
          return { version: 1 };
        },
        "history.clean": () => {
          oldRows = 0;
          return { version: 2 };
        },
      },
    },
  });

  await app.press("id:open-settings");
  await app.press("id:storage-history");
  await app.waitFor("3 条 · 3 KiB");
  app.onDialog(() => "删除");
  await app.press("id:retention-maxRecords");
  await app.press("50 条");
  await app.waitFor("保留规则已保存。");
  expect(retention).toEqual({ maxRecords: 50 });
  await app.press("id:retention-maxDays");
  await app.press("自定义…");
  await app.type("自定义保留值", "42");
  await app.press("应用");
  await app.waitUntil(() => retention.maxDays === 42);
  expect(retention).toEqual({ maxRecords: 50, maxDays: 42 });

  await app.press("id:clean-week");
  await app.waitFor("0 条 · 0 B");
  expect(app.host.calls().filter(({ name }) => name === "history.clean")).toEqual([
    { name: "history.clean", data: { scope: "week" } },
  ]);
});

test("opts into iCloud and displays asynchronous sync state", async () => {
  const app = await open("./App.tsx", {
    host: {
      handlers: {
        "history.list": { version: 0, items: [] },
        "settings.read": { keyboardAutoCapture: false, appAutoCapture: false },
        "permissions.read": { keyboardFullAccess: null, pasteFromOtherApps: null },
        "collections.storage": { count: 0, bytes: 0, collections: [] },
        "history.management": { retention: {}, stats: [], allocatedBytes: 0 },
        "cloud.read": { enabled: false, phase: "off", message: "仅存储在此设备。" },
        "cloud.update": { enabled: true, phase: "syncing", message: "等待 iCloud 确认。" },
      },
    },
  });
  await app.press("id:open-settings");
  await app.waitFor("仅存储在此设备。");
  app.onDialog(() => "开启");
  await app.press("使用 iCloud 存储");
  await app.waitFor("等待 iCloud 确认。");
  await app.host.send("cloud.changed", { enabled: true, phase: "failed", message: "iCloud Drive 不可用。" });
  await app.waitFor("iCloud Drive 不可用。");
  await app.host.send("cloud.changed", { enabled: true, phase: "synced", message: "已同步到 iCloud。" });
  await app.waitFor("已同步到 iCloud。");
  expect(app.host.calls().filter(({ name }) => name === "cloud.update")).toEqual([
    { name: "cloud.update", data: { enabled: true } },
  ]);
});

test("swipes history rows to edit, add to a collection, and delete", async () => {
  let row: ClipSummary | undefined = first;
  const app = await open("./App.tsx", {
    host: {
      handlers: {
        "history.list": () => ({ version: 1, items: row ? [row] : [] }),
        "history.detail": () => ({ ...row, text: "原始正文" }),
        "history.edit": ({ title }: { title: string }) => {
          row = { ...first, title };
          return { version: 1 };
        },
        "history.delete": () => {
          row = undefined;
          return { version: 1 };
        },
        "collections.list": { items: [{ id: "9", name: "工作" }] },
        "history.addToCollection": { version: 1 },
      },
    },
  });

  await app.waitFor("第一条记录");
  await app.drag("id:history-row-2", { x: 140 });
  await app.press("id:history-edit-2");
  await app.waitFor("编辑历史");
  await app.type("历史标题", "改过的标题");
  await app.clear("历史正文");
  await app.type("历史正文", "修改后的正文");
  await app.press("id:save-history-edit");
  await app.waitFor("改过的标题");

  await app.drag("id:history-row-2", { x: 140 });
  app.onDialog(() => "工作");
  await app.press("id:history-add-2");
  await app.waitFor("已添加到「工作」。");

  await app.drag("id:history-row-2", { x: -130 });
  app.onDialog(() => "删除");
  await app.press("id:history-delete-2");
  await app.waitFor("剪贴板历史为空");

  expect(app.host.calls().filter(({ name }) => [
    "history.edit", "history.addToCollection", "history.delete",
  ].includes(name))).toEqual([
    { name: "history.edit", data: { id: "2", title: "改过的标题", text: "修改后的正文" } },
    { name: "history.addToCollection", data: { id: "2", collectionId: "9" } },
    { name: "history.delete", data: { id: "2" } },
  ]);
});

test("searches collection names and the contents of the selected collection", async () => {
  const app = await open("./App.tsx", {
    host: { handlers: {
      "history.list": { version: 1, items: [] },
      "collections.list": { items: [{ id: "7", name: "工作" }, { id: "8", name: "旅行" }] },
      "snippets.list": ({ query }: { query?: string }) => ({
        items: !query || "会议纪要".includes(query)
          ? [{ id: "1", title: "会议纪要", preview: "周计划" }]
          : [],
      }),
    } },
  });

  await app.press("集合");
  await app.type("id:collections-search", "工作");
  expect(app.shows("旅行")).toBe(false);
  await app.press("工作");
  await app.waitFor("会议纪要");
  await app.type("id:collections-search", "地址");
  await app.waitFor("没有匹配的内容");
  expect(app.host.calls().filter(({ name }) => name === "snippets.list").at(-1)).toEqual({
    name: "snippets.list", data: { collectionId: "7", query: "地址" },
  });
});
