import { expect, open, test } from "nsh/test";

test("selects a searchable symbol and keeps the draft on return to the collection form", async () => {
  const app = await open("./App.tsx", {
    host: { handlers: {
      "history.list": { version: 1, items: [] },
      "collections.list": { items: [] },
      "collections.save": { version: 2 },
    } },
  });

  await app.press("集合");
  await app.press("id:collections-add");
  await app.press("新建集合");
  await app.type("名称", "摄影");
  await app.press("id:collections-more-icons");
  await app.waitFor("选取图标");
  await app.type("id:collection-icon-search", "camera");
  await app.press("相机");
  await app.press("保存");

  expect(app.host.calls().filter(({ name }) => name === "collections.save")).toEqual([
    { name: "collections.save", data: { name: "摄影", icon: "camera" } },
  ]);
});
