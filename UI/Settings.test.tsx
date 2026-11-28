import { expect, open, test } from "nsh/test";
import type { Permissions } from "./bridge";

test("refreshes observed permissions and expands storage by history or collection", async () => {
  let permissions: Permissions = { keyboardFullAccess: null, pasteFromOtherApps: false };
  const app = await open("./App.tsx", {
    host: {
      handlers: {
        "history.list": { version: 1, items: [] },
        "settings.read": { keyboardAutoCapture: false, appAutoCapture: false },
        "permissions.read": () => permissions,
        "permissions.open": {},
        "cloud.read": { enabled: false, phase: "off", message: "仅存储在此设备。" },
        "history.management": {
          retention: {},
          allocatedBytes: 4_096,
          stats: [
            { scope: "all", count: 2, bytes: 1_024 },
            { scope: "week", count: 1, bytes: 512 },
          ],
        },
        "collections.storage": {
          count: 1, bytes: 32,
          collections: [{ id: "3", name: "常用回复", count: 1, bytes: 32 }],
        },
      },
    },
  });
  await app.press("id:open-settings");
  await app.waitFor("待验证");
  await app.waitFor("未允许");

  await app.press("id:permission-keyboard");
  await app.press("id:permission-paste");
  expect(app.host.calls().filter(({ name }) => name === "permissions.open")).toEqual([
    { name: "permissions.open", data: { permission: "keyboard" } },
    { name: "permissions.open", data: { permission: "paste" } },
  ]);

  permissions = { keyboardFullAccess: true, pasteFromOtherApps: true };
  await app.host.send("app.active", {});
  await app.waitUntil(() => app.count("上次验证通过") === 2);

  await app.waitFor("2 条 · 1 KiB");
  await app.waitFor("1 条 · 32 B");
  expect(app.shows("一周以前")).toBe(false);
  expect(app.shows("常用回复")).toBe(false);

  await app.press("id:storage-history");
  await app.waitFor("一周以前");
  await app.press("id:storage-collections");
  await app.waitFor("常用回复");
  expect(app.shows("一周以前")).toBe(true);

  await app.press("id:storage-history");
  await app.waitUntil(() => !app.shows("一周以前"));
  expect(app.shows("常用回复")).toBe(true);
});
