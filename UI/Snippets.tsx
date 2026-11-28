import { batch, cleanup, List, Scroll, signal, Text, View, type JSX } from "nsh";
import { createNavStack, Input, Menu, MenuItem, NavPage, NavStack } from "nsh/base";
import {
  clipboard,
  ClipboardImage,
  CollectionIcon,
  errorStatus,
  hasNativeUI,
  NativeMenuButton,
  type MenuChoice,
  type Snippet,
  type SnippetCollection,
  type SnippetSummary,
  type Status,
} from "./bridge";
import { Action, confirmDelete, GlassIconButton, LargeTitle, SearchField } from "./components";

import { CollectionIconBrowser, CollectionIconOption, iconPresets, isListedCollectionIcon } from "./CollectionIcons";

const allContent: SnippetCollection = { id: "", name: "全部内容", icon: "tray.full" };
const fieldClass = "min-h-12 rounded-xl bg-card px-4 text-base text-foreground";
const menuClass = "rounded-t-3xl bg-card px-5 pb-6 pt-4";

function CollectionRow(props: { collection: SnippetCollection; onOpen: () => void }): JSX.Element {
  return (
    <View role="button" accessibilityLabel={props.collection.name} onPress={props.onOpen}
      class="mx-5 mb-2 min-h-14 flex-row items-center gap-3 rounded-2xl bg-card px-4 active:bg-accent">
      <CollectionIcon icon={props.collection.icon ?? "folder"} class="h-6 w-6" />
      <Text class="flex-1 text-base font-medium text-card-foreground" style={{ numberOfLines: 1 }}>
        {props.collection.name}
      </Text>
      <CollectionIcon icon="chevron.right" class="h-3 w-3 opacity-45" />
    </View>
  );
}

function SnippetRow(props: { item: SnippetSummary; onOpen: () => void; onCopy: () => void }): JSX.Element {
  const image = () => props.item.kind === "image";
  const title = () => props.item.title || (image() ? "图片" : "");
  return (
    <View class="mx-5 mb-2 min-h-[72px] flex-row items-center gap-2 rounded-2xl bg-card pr-2">
      <View role="button" accessibilityLabel={title() || props.item.preview} onPress={props.onOpen}
        class="min-h-[72px] min-w-0 flex-1 flex-row items-center gap-3 rounded-2xl px-4 py-2.5 active:bg-accent">
        <If when={image()}>
          <ClipboardImage clipID={props.item.id} thumbnail={true} snippet={true}
            class="h-12 w-12 overflow-hidden rounded-xl bg-muted" />
        </If>
        <View class="min-w-0 flex-1 gap-1">
          <If when={title()}>
            <Text class="text-base font-medium text-card-foreground" style={{ numberOfLines: 1 }}>{title()}</Text>
          </If>
          <If when={!image()}>
            <Text class={title() ? "text-sm text-muted-foreground" : "text-base text-card-foreground"}
              style={{ numberOfLines: 2 }}>
              {props.item.preview}
            </Text>
          </If>
        </View>
      </View>
      <View role="button" accessibilityLabel={image() ? "复制图片" : "复制文字"} onPress={props.onCopy}
        class="h-11 w-11 items-center justify-center rounded-full active:bg-accent">
        <CollectionIcon icon="doc.on.doc" class="h-5 w-5" />
      </View>
    </View>
  );
}

const newCollection: SnippetCollection = { id: "", name: "" };
const addText: MenuChoice = { id: "text", label: "添加常用文本", icon: "square.and.pencil" };
const editCollection: MenuChoice = { id: "edit", label: "编辑集合", icon: "pencil" };

function CollectionMenu(props: { choices: MenuChoice[]; onChoose: (id: string) => void }): JSX.Element {
  return (
    <If when={hasNativeUI} else={
      <Menu popupClass={menuClass}
        trigger={<GlassIconButton symbol="plus" label="新建" testID="collections-add" />}>
        <Each of={props.choices}>
          {(item) => (
            <MenuItem accessibilityLabel={item().label} onSelect={() => props.onChoose(item().id)}
              class="min-h-12 flex-row items-center gap-3 rounded-xl px-3 active:bg-accent">
              <If when={item().icon}>{(icon) => <CollectionIcon icon={icon()} class="h-5 w-5" />}</If>
              <Text class="text-base text-foreground">{item().label}</Text>
            </MenuItem>
          )}
        </Each>
      </Menu>
    }>
      <NativeMenuButton class="h-12 w-12 shrink-0" icon="plus" label="新建"
        testID="collections-add" items={props.choices} onSelect={({ id }) => props.onChoose(id)} />
    </If>
  );
}

function CollectionHeader(props: { title: string; onBack?: () => void; trailing?: JSX.Element; children?: JSX.Element }): JSX.Element {
  return (
    <View class="gap-3 px-5 pb-3 pt-3">
      <View class="min-h-12 flex-row items-center gap-3">
        <If when={props.onBack}>
          {(back) => <GlassIconButton symbol="chevron.left" label="返回" onPress={back()} testID="collections-back" />}
        </If>
        <LargeTitle label={props.title} />
        {props.trailing}
      </View>
      {props.children}
    </View>
  );
}

type Report = (error: unknown) => void;
type Notify = (message: string) => void;
type ChangeListener = () => void;

function CollectionsIndex(props: {
  collections: SnippetCollection[];
  failed: boolean;
  refresh: () => Promise<void>;
  onReport: Report;
  onOpen: (id: string) => void;
  onNewCollection: () => void;
  onNewText: () => void;
}): JSX.Element {
  const query = signal("");
  const refreshing = signal(false);
  const visibleCollections = () => {
    const search = query().trim().toLocaleLowerCase();
    const all = [allContent, ...props.collections];
    return search ? all.filter(({ name }) => name.toLocaleLowerCase().includes(search)) : all;
  };
  async function refresh() {
    if (refreshing()) return;
    refreshing.set(true);
    try {
      await props.refresh();
    } catch (error) {
      props.onReport(error);
    } finally {
      refreshing.set(false);
    }
  }

  return (
    <>
      <CollectionHeader title="集合" trailing={
        <CollectionMenu choices={[{ id: "new", label: "新建集合", icon: "folder.badge.plus" }, addText]}
          onChoose={(id) => { if (id === "new") props.onNewCollection(); else props.onNewText(); }} />
      }>
        <SearchField label="搜索集合" testID="collections-search" value={query()} onChange={(value) => query.set(value)} />
      </CollectionHeader>
      <List each={visibleCollections()} keyExtractor={(item) => item.id} estimatedItemSize={64}
        class="flex-1" contentClass="pb-24" testID="collections-list"
        onRefresh={() => void refresh()} refreshing={refreshing()}
        empty={() => <Text class="px-5 py-10 text-center text-muted-foreground">没有匹配的集合</Text>}
        footer={() => (
          <If when={props.failed}>
            <View class="mx-5 mt-2">
              <Action label="重试" onPress={() => void refresh()} disabled={refreshing()} />
            </View>
          </If>
        )}>
        {(collection) => <CollectionRow collection={collection()} onOpen={() => props.onOpen(collection().id)} />}
      </List>
    </>
  );
}

function CollectionContents(props: {
  id: string;
  collection?: SnippetCollection;
  isCurrent: () => boolean;
  onBack: () => void;
  onReport: Report;
  onStatus: Notify;
  onNewCollection: () => void;
  onEditCollection: (value: SnippetCollection) => void;
  onEditSnippet: (value: Snippet, onChanged: ChangeListener) => void;
}): JSX.Element {
  const query = signal("");
  const items = signal<SnippetSummary[]>([]);
  const cursor = signal<string>();
  const failed = signal(false);
  const loading = signal(false);
  const refreshing = signal(false);
  let request = 0;
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  cleanup(() => {
    ++request;
    clearTimeout(searchTimer);
  });

  async function load(before?: string) {
    const latest = ++request;
    batch(() => {
      loading.set(true);
      failed.set(false);
    });
    try {
      const result = await clipboard.snippets(before, props.id || undefined, query());
      if (latest !== request) return;
      batch(() => {
        items.set(before ? [...items(), ...result.items] : result.items);
        cursor.set(result.next);
      });
    } catch (error) {
      if (latest !== request) return;
      failed.set(true);
      props.onReport(error);
    } finally {
      if (latest === request) loading.set(false);
    }
  }

  void load();

  function changeSearch(value: string) {
    query.set(value);
    cursor.set(undefined);
    ++request;
    loading.set(true);
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => { void load(); }, 150);
  }

  function loadMore() {
    const before = cursor();
    if (before && !loading() && !failed()) void load(before);
  }

  async function refresh() {
    if (refreshing()) return;
    clearTimeout(searchTimer);
    refreshing.set(true);
    await load();
    refreshing.set(false);
  }

  async function openSnippet(id: string) {
    try {
      const snippet = await clipboard.snippet(id);
      if (props.isCurrent()) props.onEditSnippet(snippet, () => void load());
    } catch (error) {
      props.onReport(error);
    }
  }

  async function copySnippet(id: string) {
    try {
      await clipboard.copySnippet(id);
      props.onStatus("已复制。");
    } catch (error) {
      props.onReport(error);
    }
  }

  const choices = [addText, props.id ? editCollection : { id: "new", label: "添加集合", icon: "folder.badge.plus" }];

  function choose(id: string) {
    switch (id) {
      case "new": props.onNewCollection(); break;
      case "edit": if (props.collection) props.onEditCollection(props.collection); break;
      case "text":
        props.onEditSnippet({ id: "", title: "", text: "", collectionId: props.id || undefined }, () => void load());
        break;
    }
  }

  return (
    <>
      <CollectionHeader title={props.collection?.name ?? allContent.name} onBack={props.onBack}
        trailing={<CollectionMenu choices={choices} onChoose={choose} />}>
        <SearchField label="搜索集合内容" testID="collections-search" value={query()} onChange={changeSearch} />
      </CollectionHeader>
      <List each={items()} keyExtractor={(item) => item.id} estimatedItemSize={80}
        class="flex-1" contentClass="pb-24" testID="collection-contents"
        onRefresh={() => void refresh()} refreshing={refreshing()} onLoadMore={loadMore}
        footer={() => (
          <If when={failed() || cursor() !== undefined}>
            <View class="mx-5 mt-2">
              <Action label={failed() ? "重试" : "载入更多"} disabled={loading()}
                onPress={() => void load(cursor())} />
            </View>
          </If>
        )}
        empty={() => (
          <If when={!loading()}>
            <Text class="px-5 py-10 text-center text-muted-foreground">
              {failed() ? "无法读取集合内容" : query() ? "没有匹配的内容" : "还没有内容"}
            </Text>
          </If>
        )}>
        {(item) => <SnippetRow item={item()} onOpen={() => void openSnippet(item().id)} onCopy={() => void copySnippet(item().id)} />}
      </List>
    </>
  );
}

function CollectionEditor(props: {
  collection: SnippetCollection;
  onBrowse: (selected: string, onChoose: (icon: string) => void) => void;
  onBack: () => void;
  onSave: (collection: SnippetCollection) => Promise<void>;
  onDelete: (id: string) => Promise<void>;
}): JSX.Element {
  const draft = signal(props.collection);
  const initialIcon = props.collection.icon ?? "";
  const freeformIcon = signal(isListedCollectionIcon(initialIcon) ? "" : initialIcon);
  const busy = signal(false);
  const selectedIcon = () => draft().icon?.trim() || "folder";
  const isSuggestedIcon = () => iconPresets.some((row) => row.some(({ icon }) => icon === selectedIcon()));

  function chooseIcon(icon: string) {
    batch(() => {
      freeformIcon.set("");
      draft.update((entry) => ({ ...entry, icon }));
    });
  }

  async function perform(action: () => Promise<void>) {
    if (busy()) return;
    busy.set(true);
    try {
      await action();
    } finally {
      busy.set(false);
    }
  }

  return (
    <>
      <CollectionHeader title={draft().id ? "编辑集合" : "新建集合"} onBack={props.onBack} />
      <Scroll class="flex-1" keyboardDismissMode="on-drag" keyboardShouldPersistTaps="handled">
        <View class="gap-3 px-5 pb-24">
          <Text class="font-semibold text-foreground">名称</Text>
          <Input value={draft().name} placeholder="例如工作或旅行" accessibilityLabel="名称"
            class={fieldClass} onChange={({ value }) => draft.update((entry) => ({ ...entry, name: value }))} />
          <Text class="font-semibold text-foreground">图标</Text>
          <Each of={iconPresets}>
            {(row, index) => (
              <View class="flex-row gap-2">
                <Each of={row()}>
                  {(option) => (
                    <CollectionIconOption icon={option().icon} label={option().label} selected={selectedIcon() === option().icon}
                      onPress={() => chooseIcon(option().icon)} />
                  )}
                </Each>
                <If when={index() === iconPresets.length - 1}>
                  <CollectionIconOption icon="plus" label="更多图标" expandable
                    onPress={() => props.onBrowse(selectedIcon(), chooseIcon)} />
                </If>
              </View>
            )}
          </Each>
          <View class="min-h-12 flex-row items-center rounded-xl bg-card">
            <Input value={freeformIcon()} placeholder="输入 SF Symbols 名称或 emoji"
              accessibilityLabel="自定义图标" autoCapitalize="none" autoCorrect={false}
              class="min-h-12 min-w-0 flex-1 px-4 text-base text-foreground"
              onChange={({ value }) => {
                freeformIcon.set(value);
                draft.update((entry) => ({ ...entry, icon: value }));
              }} />
            <If when={!isSuggestedIcon() && isListedCollectionIcon(selectedIcon())}>
              <CollectionIcon icon={selectedIcon()} class="mr-4 h-5 w-5" />
            </If>
          </View>
          <Action label="保存" tone="primary" onPress={() => void perform(() => props.onSave(draft()))}
            disabled={busy() || !draft().name.trim()} />
          <If when={draft().id}>
            <Action label="删除集合" tone="danger" onPress={() => void perform(() => props.onDelete(draft().id))} disabled={busy()} />
          </If>
        </View>
      </Scroll>
    </>
  );
}

function CollectionDropdown(props: {
  id?: string;
  collections: SnippetCollection[];
  disabled: boolean;
  onChange: (id: string | undefined) => void;
}): JSX.Element {
  const choices = (): MenuChoice[] => [
    { id: "none", label: "未分组", selected: props.id === undefined },
    ...props.collections.map(({ id, name, icon }) => ({ id, label: name, icon, selected: props.id === id })),
  ];
  const title = () => props.collections.find(({ id }) => id === props.id)?.name ?? "未分组";
  const choose = (id: string) => props.onChange(id === "none" ? undefined : id);

  return (
    <View class="rounded-xl bg-card">
      <If when={hasNativeUI} else={
        <Menu popupClass={menuClass} trigger={
          <View role="button" testID="snippet-collection" accessibilityLabel="选择集合" disabled={props.disabled}
            class="min-h-12 flex-row items-center justify-between gap-3 px-4">
            <Text class="min-w-0 flex-1 text-base text-card-foreground">{title()}</Text>
            <CollectionIcon icon="chevron.up.chevron.down" tint="secondary" class="h-3 w-3" />
          </View>
        }>
          <Each of={choices()}>
            {(item) => (
              <MenuItem role="menuitemradio" checked={item().selected} onSelect={() => choose(item().id)}
                class="min-h-11 justify-center px-3">
                <Text class="text-base text-foreground">{item().label}</Text>
              </MenuItem>
            )}
          </Each>
        </Menu>
      }>
        <NativeMenuButton icon="chevron.up.chevron.down" label="选择集合" title={title()}
          items={choices()} disabled={props.disabled} testID="snippet-collection"
          class="h-12 min-w-0" onSelect={({ id }) => choose(id)} />
      </If>
    </View>
  );
}

function SnippetEditor(props: {
  snippet: Snippet;
  collections: SnippetCollection[];
  onBack: () => void;
  onSave: (snippet: Snippet) => Promise<void>;
  onDelete: (id: string) => Promise<void>;
}): JSX.Element {
  const draft = signal(props.snippet);
  const busy = signal(false);
  const image = props.snippet.kind === "image";
  const title = props.snippet.id ? image ? "编辑图片" : "编辑文本" : "添加常用文本";

  async function perform(action: () => Promise<void>) {
    if (busy()) return;
    busy.set(true);
    try {
      await action();
    } finally {
      busy.set(false);
    }
  }

  return (
    <>
      <CollectionHeader title={title} onBack={props.onBack} />
      <Scroll class="flex-1" keyboardDismissMode="on-drag" keyboardShouldPersistTaps="handled">
        <View class="gap-3 px-5 pb-24">
          <Text class="font-semibold text-foreground">标题（可选）</Text>
          <Input value={draft().title} placeholder="例如配送地址" accessibilityLabel="标题"
            class={fieldClass} onChange={({ value }) => draft.update((entry) => ({ ...entry, title: value }))} />
          <If when={image} else={
            <>
              <Text class="font-semibold text-foreground">正文</Text>
              <Input multiline value={draft().text} placeholder="输入要粘贴的常用文本" accessibilityLabel="正文"
                class="min-h-[140px] rounded-xl bg-card px-4 py-2 text-base text-foreground"
                onChange={({ value }) => draft.update((entry) => ({ ...entry, text: value }))} />
            </>
          }>
            <ClipboardImage clipID={draft().id} thumbnail={false} snippet={true}
              class="h-60 w-full overflow-hidden rounded-2xl bg-muted" />
          </If>
          <Text class="font-semibold text-foreground">集合</Text>
          <CollectionDropdown id={draft().collectionId} collections={props.collections} disabled={busy() || !props.collections.length}
            onChange={(collectionId) => draft.update((entry) => ({ ...entry, collectionId }))} />
          <Action label="保存" tone="primary" onPress={() => void perform(() => props.onSave(draft()))}
            disabled={busy() || (!image && !draft().text.trim())} />
          <If when={draft().id}>
            <Action label="删除" tone="danger" onPress={() => void perform(() => props.onDelete(draft().id))} disabled={busy()} />
          </If>
        </View>
      </Scroll>
    </>
  );
}

type CollectionRoute =
  | { kind: "index" }
  | { kind: "contents"; id: string }
  | { kind: "collection"; collection: SnippetCollection }
  | { kind: "snippet"; snippet: Snippet; onChanged?: ChangeListener }
  | { kind: "icons"; selected: string; onChoose: (icon: string) => void };

export function Snippets(props: { onBack: () => void; onStatus?: (status: Status) => void }): JSX.Element {
  const nav = createNavStack<CollectionRoute>([{ kind: "index" }]);
  const collections = signal<SnippetCollection[]>([]);
  const collectionFailed = signal(false);
  let request = 0;
  cleanup(() => { ++request; });

  const report: Report = (error) => props.onStatus?.(errorStatus(error));
  const status: Notify = (message) => props.onStatus?.({ level: "info", message });
  const isCurrent = (route: CollectionRoute) => nav.routes().at(-1) === route;
  const onBack = () => nav.pop();
  const onNewCollection = () => nav.push({ kind: "collection", collection: newCollection });
  const onEditSnippet = (snippet: Snippet, onChanged?: ChangeListener) => nav.push({ kind: "snippet", snippet, onChanged });

  async function loadCollections() {
    const latest = ++request;
    collectionFailed.set(false);
    try {
      const result = await clipboard.collections();
      if (latest === request) collections.set(result.items);
    } catch (error) {
      if (latest !== request) return;
      collectionFailed.set(true);
      throw error;
    }
  }

  void loadCollections().catch(report);

  async function change(action: () => Promise<void>) {
    try {
      await action();
    } catch (error) {
      report(error);
    }
  }

  function render(route: CollectionRoute): JSX.Element {
    switch (route.kind) {
      case "index":
        return <CollectionsIndex collections={collections()} failed={collectionFailed()} refresh={loadCollections} onReport={report}
          onOpen={(id) => nav.push({ kind: "contents", id })} onNewCollection={onNewCollection}
          onNewText={() => onEditSnippet({ id: "", title: "", text: "" })} />;
      case "contents":
        return <CollectionContents id={route.id} collection={collections().find(({ id }) => id === route.id)}
          isCurrent={() => isCurrent(route)} onBack={onBack} onReport={report} onStatus={status}
          onNewCollection={onNewCollection} onEditCollection={(collection) => nav.push({ kind: "collection", collection })}
          onEditSnippet={onEditSnippet} />;
      case "collection":
        return <CollectionEditor collection={route.collection} onBack={onBack}
          onBrowse={(selected, onChoose) => nav.push({ kind: "icons", selected, onChoose })}
          onSave={(value) => change(async () => {
            await clipboard.saveCollection(value);
            if (isCurrent(route)) nav.pop();
            await loadCollections();
            status(value.id ? "集合已更新。" : "集合已创建。");
          })}
          onDelete={(id) => change(async () => {
            if (!await confirmDelete("删除这个集合？", "其中的内容会保留在「全部内容」。")) return;
            await clipboard.deleteCollection(id);
            if (isCurrent(route)) nav.popToRoot();
            await loadCollections();
            status("集合已删除。");
          })} />;
      case "snippet":
        return <SnippetEditor snippet={route.snippet} collections={collections()} onBack={onBack}
          onSave={(value) => change(async () => {
            await clipboard.saveSnippet(value);
            if (isCurrent(route)) nav.pop();
            route.onChanged?.();
            status("内容已保存。");
          })}
          onDelete={(id) => change(async () => {
            if (!await confirmDelete("删除这条内容？", "删除后，将无法再从键盘的「集合」中粘贴。")) return;
            await clipboard.deleteSnippet(id);
            if (isCurrent(route)) nav.pop();
            route.onChanged?.();
            status("内容已删除。");
          })} />;
      case "icons":
        return (
          <>
            <CollectionHeader title="选取图标" onBack={onBack} />
            <CollectionIconBrowser selected={route.selected} onChoose={(icon) => {
              route.onChoose(icon);
              nav.pop();
            }} />
          </>
        );
    }
  }

  return (
    <NavStack state={nav} class="flex-1" testID="collections-stack">
      {(route) => <NavPage class="flex-1 bg-background" headerVisible={false}>{render(route)}</NavPage>}
    </NavStack>
  );
}
