import { announce, batch, cleanup, effect, host, mount, safeAreaInsets, signal, View } from "nsh";
import {
  clipboard,
  errorStatus,
  type ClipDetail as Detail,
  type ClipSummary,
  type CopyFormat,
  type Filter,
  type Settings as SettingsValues,
  type Status,
} from "./bridge";
import { ClipDetail } from "./ClipDetail";
import { confirmDelete, StatusLine } from "./components";
import { History } from "./History";
import { Settings } from "./Settings";

function App() {
  const insets = safeAreaInsets();
  const page = signal<"history" | "detail" | "settings">("history");
  const items = signal<ClipSummary[]>([]);
  const filter = signal<Filter>("all");
  const query = signal("");
  const beforeID = signal<string>();
  const detail = signal<Detail>();
  const settings = signal<SettingsValues>();
  const status = signal<Status>();
  const loading = signal(true);
  const loadFailed = signal(false);
  const busy = signal(false);

  let listRequest = 0;
  let selectionRequest = 0;
  let latestVersion = -1;

  function showStatus(value: Status) {
    status.set(value);
    announce(value.message);
  }

  async function load(filterValue: Filter, search: string, cursor?: string) {
    const request = ++listRequest;
    loading.set(true);
    loadFailed.set(false);
    try {
      const result = await clipboard.list(filterValue, search, cursor);
      if (request !== listRequest || result.version < latestVersion) return;
      latestVersion = result.version;
      batch(() => {
        items.set(cursor ? [...items(), ...result.items] : result.items);
        beforeID.set(result.nextBeforeID);
      });
    } catch (error) {
      if (request !== listRequest) return;
      loadFailed.set(true);
      showStatus(errorStatus(error));
    } finally {
      if (request === listRequest) loading.set(false);
    }
  }

  function refresh() {
    return load(filter(), query());
  }

  function loadMore() {
    const cursor = beforeID();
    if (cursor && !loading()) void load(filter(), query(), cursor);
  }

  function changeFilter(value: Filter) {
    if (filter() === value) return;
    filter.set(value);
  }

  effect(() => {
    const filterValue = filter();
    const search = query();
    ++listRequest;
    beforeID.set(undefined);
    loading.set(true);
    const debounce = setTimeout(() => void load(filterValue, search), search ? 150 : 0);
    cleanup(() => clearTimeout(debounce));
  });

  cleanup(host.on<{ version: number }>("history.changed", ({ version }) => {
    if (version > latestVersion) {
      latestVersion = version;
      void refresh();
    }
  }));
  cleanup(host.on<Status>("capture.status", showStatus));

  function back() {
    ++selectionRequest;
    page.set("history");
    status.set(undefined);
  }

  async function openDetail(id: string) {
    const request = ++selectionRequest;
    try {
      const item = await clipboard.detail(id);
      if (request !== selectionRequest) return;
      batch(() => {
        detail.set(item);
        status.set(undefined);
        page.set("detail");
      });
    } catch (error) {
      if (request === selectionRequest) showStatus(errorStatus(error));
    }
  }

  async function perform(operation: () => Promise<void>) {
    if (busy()) return;
    busy.set(true);
    try {
      await operation();
    } catch (error) {
      showStatus(errorStatus(error));
    } finally {
      busy.set(false);
    }
  }

  function loadSettings() {
    return perform(async () => settings.set(await clipboard.readSettings()));
  }

  function openSettings() {
    ++selectionRequest;
    status.set(undefined);
    page.set("settings");
    void loadSettings();
  }

  function copy(item: Detail, format?: CopyFormat) {
    return perform(async () => {
      await clipboard.copy(item.id, format);
      showStatus({
        message: item.kind === "image" ? "图片已复制，在目标 App 中选择粘贴。" : "已复制。",
        level: "info",
      });
    });
  }

  function remove(item: Detail) {
    return perform(async () => {
      if (!await confirmDelete("删除这条历史？", "这条记录将从本机历史中移除。")) return;
      await clipboard.remove(item.id);
      back();
      void refresh();
    });
  }

  function clearHistory() {
    return perform(async () => {
      if (!await confirmDelete("清空历史？", "这会删除本机保存的所有历史记录。")) return;
      await clipboard.clear();
      showStatus({ message: "历史已清空。", level: "info" });
      void refresh();
    });
  }

  return (
    <View
      class="flex-1 bg-background"
      style={{
        paddingTop: insets().top,
        paddingRight: insets().right,
        paddingBottom: insets().bottom,
        paddingLeft: insets().left,
      }}
    >
      <If when={page() === "history"}>
        <History
          items={items()}
          filter={filter()}
          query={query()}
          loading={loading()}
          failed={loadFailed()}
          hasMore={beforeID() !== undefined}
          onFilter={changeFilter}
          onQuery={(value) => query.set(value)}
          onOpen={(id) => void openDetail(id)}
          onSettings={openSettings}
          onRefresh={() => void refresh()}
          onMore={loadMore}
        />
      </If>
      <If when={page() === "detail" ? detail() : undefined}>
        {(item) => (
          <ClipDetail
            item={item()}
            busy={busy()}
            onBack={back}
            onCopy={(format) => void copy(item(), format)}
            onDelete={() => void remove(item())}
          />
        )}
      </If>
      <If when={page() === "settings"}>
        <Settings
          values={settings()}
          busy={busy()}
          onBack={back}
          onUpdate={(values) => void perform(async () => settings.set(await clipboard.updateSettings(values)))}
          onOpenSettings={() => void perform(async () => { await clipboard.openSettings(); })}
          onClear={() => void clearHistory()}
          onReload={() => void loadSettings()}
        />
      </If>
      <If when={status()}>
        {(value) => (
          <View class="shrink-0">
            <StatusLine status={value()} />
          </View>
        )}
      </If>
    </View>
  );
}

mount(App);
