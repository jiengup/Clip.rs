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
        "settings.read": settings,
        "history.clear": { version: 1 },
      },
    },
  });

  await app.press("id:open-settings");
  await app.waitFor("切到键盘时收录");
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
