import { announce, batch, cleanup, createAnimatedValue, effect, host, mount, reduceMotion, safeAreaInsets, signal, Text, View, type JSX } from "nsh";
import { AlertDialog, createNavStack, NavPage, NavStack } from "nsh/base";
import {
  clipboard,
  CollectionIcon,
  errorStatus,
  hasNativeUI,
  NativeTabBar,
  type ClipDetail as Detail,
  type ClipSummary,
  type CopyFormat,
  type Filter,
  type Settings as SettingsValues,
  type Status,
} from "./bridge";
import { ClipDetail } from "./ClipDetail";
import { confirmDelete, glassStyle, StatusLine } from "./components";
import { History } from "./History";
import { Settings } from "./Settings";
import { Snippets } from "./Snippets";

const tabs = [
  { id: "history", label: "历史", icon: "clock" },
  { id: "snippets", label: "集合", icon: "folder" },
  { id: "settings", label: "设置", icon: "gearshape" },
] as const;

type Tab = typeof tabs[number]["id"];
type HistoryRoute = { screen: "list" | "detail" | "edit" };
const nativeTabs = tabs.map(({ label, icon }) => ({ label, icon }));

function FloatingTabs(props: { tab: Tab; onChange: (tab: Tab) => void }): JSX.Element {
  if (hasNativeUI) {
    return (
      <View class="absolute bottom-0 left-0 right-0 h-[82px]" style={{ pointerEvents: "box-none" }}>
        <NativeTabBar class="flex-1" tabs={nativeTabs}
          index={tabs.findIndex(({ id }) => id === props.tab)}
          onSelect={({ index }) => { const tab = tabs[index]; if (tab) props.onChange(tab.id); }} />
      </View>
    );
  }
  return (
    <View class="absolute bottom-1 left-0 right-0 items-center" style={{ pointerEvents: "box-none" }}>
      <View role="tablist" class="h-[60px] flex-row items-center rounded-full p-1" style={glassStyle}>
        <Each of={tabs}>
          {(tab) => {
            const selected = () => props.tab === tab().id;
            return (
              <View
                role="tab"
                accessibilityLabel={tab().label}
                accessibilityState={{ selected: selected() }}
                testID={tab().id === "settings" ? "open-settings" : `tab-${tab().id}`}
                class={`h-[52px] w-24 items-center justify-center gap-0.5 rounded-full active:opacity-70 ${selected() ? "bg-accent" : ""}`}
                onPress={() => props.onChange(tab().id)}
              >
                <CollectionIcon icon={tab().icon} tint={selected() ? "blue" : "label"} class="h-5 w-5" />
                <Text class={`text-xs font-semibold ${selected() ? "text-accent-foreground" : "text-foreground"}`}>{tab().label}</Text>
              </View>
            );
          }}
        </Each>
      </View>
    </View>
  );
}

function App() {
  const insets = safeAreaInsets();
  const tab = signal<Tab>("history");
  const historyNav = createNavStack<HistoryRoute>([{ screen: "list" }]);
  const historyDetailVisible = () => tab() === "history" && historyNav.routes().length > 1;
  const items = signal<ClipSummary[]>([]);
  const filter = signal<Filter>("all");
  const query = signal("");
  const beforeID = signal<string>();
  const detail = signal<Detail>();
  const settings = signal<SettingsValues>();
  const status = signal<Status>();
  const statusOpacity = createAnimatedValue(0);
  const loading = signal(true);
  const loadFailed = signal(false);
  const busy = signal(false);

  let listRequest = 0;
  let selectionRequest = 0;
  let latestVersion = -1;
  let statusTimer: ReturnType<typeof setTimeout> | undefined;
  let statusRevision = 0;
  cleanup(() => {
    ++statusRevision;
    clearTimeout(statusTimer);
  });

  function showStatus(value: Status) {
    const revision = ++statusRevision;
    clearTimeout(statusTimer);
    status.set(value);
    announce(value.message);
    if (reduceMotion()) statusOpacity.set(1);
    else void statusOpacity.timing(1, { duration: 180, easing: "easeOut" });
    statusTimer = setTimeout(async () => {
      if (reduceMotion()) statusOpacity.set(0);
      else await statusOpacity.timing(0, { duration: 220, easing: "easeIn" });
      if (revision === statusRevision) status.set(undefined);
    }, 4_000);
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
    historyNav.pop();
  }

  async function openDetail(id: string, edit = false) {
    const request = ++selectionRequest;
    try {
      const item = await clipboard.detail(id);
      if (request !== selectionRequest) return;
      batch(() => {
        detail.set(item);
        historyNav.push({ screen: edit ? "edit" : "detail" });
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

  function selectTab(next: Tab) {
    if (tab() === next) return;
    ++selectionRequest;
    tab.set(next);
    if (next === "settings") void loadSettings();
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

  function remove(id: string) {
    return perform(async () => {
      if (!await confirmDelete("删除这条历史？", "这条记录将从历史中移除。")) return;
      await clipboard.remove(id);
      if (historyDetailVisible()) historyNav.popToRoot();
      void refresh();
      showStatus({ message: "历史记录已删除。", level: "info" });
    });
  }

  function edit(id: string, title: string, text?: string) {
    const route = historyNav.routes().at(-1);
    return perform(async () => {
      await clipboard.edit(id, title, text);
      detail.update((item) => item?.id === id ? {
        ...item, title: title || undefined,
        ...(text === undefined ? {} : { text, preview: text }),
      } : item);
      if (route === historyNav.routes().at(-1)) back();
      void refresh();
      showStatus({ message: "修改已保存。", level: "info" });
    });
  }

  function addToCollection(id: string) {
    return perform(async () => {
      const { items } = await clipboard.collections();
      if (!items.length) {
        showStatus({ message: "请先在「集合」中新建一个集合。", level: "info" });
        return;
      }
      const result = await AlertDialog.show({
        title: "添加到集合",
        presentation: "actionSheet",
        actions: [...items.map(({ id, name }) => ({ id, label: name })), { id: "cancel", label: "取消", role: "cancel" }],
      });
      const collection = items.find(({ id }) => id === result.action);
      if (!collection) return;
      await clipboard.addToCollection(id, collection.id);
      showStatus({ message: `已添加到「${collection.name}」。`, level: "info" });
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
      <View class="relative flex-1">
        <If when={tab() === "history"}>
          <NavStack state={historyNav} class="flex-1" testID="history-navigation">
            {(route) => (
              <NavPage headerVisible={false} class="flex-1 bg-background">
                {route.screen === "list" ? (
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
                    onEdit={(id) => void openDetail(id, true)}
                    onAdd={(id) => void addToCollection(id)}
                    onDelete={(id) => void remove(id)}
                    onRefresh={() => void refresh()}
                    onMore={loadMore}
                  />
                ) : (
                  <If when={detail()}>
                    {(item) => (
                      <ClipDetail
                        item={item()}
                        editing={route.screen === "edit"}
                        busy={busy()}
                        onBack={back}
                        onEdit={() => historyNav.push({ screen: "edit" })}
                        onSave={(title, text) => void edit(item().id, title, text)}
                        onCopy={(format) => void copy(item(), format)}
                        onAdd={() => void addToCollection(item().id)}
                        onDelete={() => void remove(item().id)}
                      />
                    )}
                  </If>
                )}
              </NavPage>
            )}
          </NavStack>
        </If>
        <If when={tab() === "snippets"}>
          <Snippets onBack={() => selectTab("history")} onStatus={showStatus} />
        </If>
        <If when={tab() === "settings"}>
          <Settings
            values={settings()}
            busy={busy()}
            onUpdate={(values) => void perform(async () => settings.set(await clipboard.updateSettings(values)))}
            onReload={() => void loadSettings()}
            onStatus={showStatus}
          />
        </If>
        <If when={!historyDetailVisible()}>
          <FloatingTabs tab={tab()} onChange={selectTab} />
        </If>
        <If when={status()}>
          {(value) => (
            <View class="absolute left-5 right-5" style={{
              bottom: historyDetailVisible() ? 12 : 88, pointerEvents: "none", opacity: statusOpacity,
            }}>
              <StatusLine status={value()} />
            </View>
          )}
        </If>
      </View>
    </View>
  );
}

mount(App);
