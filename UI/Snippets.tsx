import { batch, List, Scroll, signal, Text, View, type JSX } from "nsh";
import { Input, Menu, MenuItem } from "nsh/base";
import {
  clipboard,
  ClipboardImage,
  CollectionIcon,
  errorStatus,
  type Snippet,
  type SnippetCollection,
  type SnippetSummary,
  type Status,
} from "./bridge";
import { Action, confirmDelete, GlassIconButton } from "./components";

const collectionIcons = [
  { icon: "folder", label: "文件夹" },
  { icon: "star", label: "星标" },
  { icon: "briefcase", label: "工作" },
  { icon: "airplane", label: "旅行" },
  { icon: "heart", label: "爱心" },
  { icon: "book", label: "书本" },
];

const allContent: SnippetCollection = { id: "", name: "全部内容", icon: "tray.full" };
const fieldClass = "min-h-12 rounded-xl bg-card px-4 text-base text-foreground";
const menuClass = "rounded-t-3xl bg-card px-5 pb-6 pt-4";

function CollectionMenuAction(props: { label: string; icon: string; onSelect: () => void }): JSX.Element {
  return (
    <MenuItem accessibilityLabel={props.label} onSelect={props.onSelect}
      class="min-h-12 flex-row items-center gap-3 rounded-xl px-3 active:bg-accent">
      <CollectionIcon icon={props.icon} class="h-5 w-5" />
      <Text class="text-base text-foreground">{props.label}</Text>
    </MenuItem>
  );
}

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

export function Snippets(props: { onBack: () => void; onStatus?: (status: Status) => void }): JSX.Element {
  const collections = signal<SnippetCollection[]>([]);
  const collectionFailed = signal(false);
  const items = signal<SnippetSummary[]>([]);
  const cursor = signal<string>();
  const listFailed = signal(false);
  const selected = signal<string>();
  const draft = signal<Snippet>();
  const collectionDraft = signal<SnippetCollection>();
  const busy = signal(false);
  const editing = () => draft() !== undefined || collectionDraft() !== undefined;
  const isDetail = () => selected() !== undefined;
  const currentCollection = () => collections().find(({ id }) => id === selected());
  const title = () => {
    const item = draft();
    const collection = collectionDraft();
    if (item) return item.id ? "编辑内容" : "添加常用文字";
    if (collection) return collection.id ? "编辑集合" : "新建集合";
    return isDetail() ? currentCollection()?.name ?? allContent.name : "集合";
  };

  async function run(action: () => Promise<void>) {
    if (busy()) return;
    busy.set(true);
    try {
      await action();
    } catch (error) {
      props.onStatus?.(errorStatus(error));
    } finally {
      busy.set(false);
    }
  }

  function info(message: string) {
    props.onStatus?.({ level: "info", message });
  }

  async function loadCollections() {
    collectionFailed.set(false);
    try {
      collections.set((await clipboard.collections()).items);
    } catch (error) {
      collectionFailed.set(true);
      throw error;
    }
  }

  async function loadSnippets(before?: string) {
    listFailed.set(false);
    try {
      const page = await clipboard.snippets(before, selected() || undefined);
      batch(() => {
        items.set(before ? [...items(), ...page.items] : page.items);
        cursor.set(page.next);
      });
    } catch (error) {
      listFailed.set(true);
      throw error;
    }
  }

  void run(loadCollections);

  function openCollection(id: string) {
    void run(async () => {
      batch(() => {
        selected.set(id);
        items.set([]);
        cursor.set(undefined);
      });
      await loadSnippets();
    });
  }

  function loadMore() {
    const before = cursor();
    if (before && !listFailed()) void run(() => loadSnippets(before));
  }

  function back() {
    if (collectionDraft()) collectionDraft.set(undefined);
    else if (draft()) draft.set(undefined);
    else if (isDetail()) selected.set(undefined);
    else props.onBack();
  }

  function saveCollection() {
    const entry = collectionDraft();
    if (!entry) return;
    void run(async () => {
      await clipboard.saveCollection(entry);
      collectionDraft.set(undefined);
      await loadCollections();
      info(entry.id ? "集合已更新。" : "集合已创建。");
    });
  }

  function removeCollection(id: string) {
    void run(async () => {
      if (!await confirmDelete("删除这个集合？", "其中的内容会保留在「全部内容」。")) return;
      await clipboard.deleteCollection(id);
      batch(() => {
        collectionDraft.set(undefined);
        selected.set(undefined);
      });
      await loadCollections();
      info("集合已删除。");
    });
  }

  function save() {
    const entry = draft();
    if (!entry) return;
    void run(async () => {
      await clipboard.saveSnippet(entry);
      draft.set(undefined);
      await loadSnippets();
      info("内容已保存。");
    });
  }

  function remove(id: string) {
    void run(async () => {
      if (!await confirmDelete("删除这条内容？", "删除后，将无法再从键盘的「集合」中粘贴。")) return;
      await clipboard.deleteSnippet(id);
      draft.set(undefined);
      await loadSnippets();
      info("内容已删除。");
    });
  }

  function openSnippet(id: string) {
    void run(async () => draft.set(await clipboard.snippet(id)));
  }

  function copySnippet(id: string) {
    void run(async () => {
      await clipboard.copySnippet(id);
      info("已复制。");
    });
  }

  return (
    <>
      <View class="relative min-h-16 flex-row items-center gap-3 px-5 pb-3 pt-1">
        <If when={editing() || isDetail()}>
          <GlassIconButton symbol="chevron.left" label="返回" onPress={back} testID="collections-back" />
        </If>
        <Text role="header" class="min-w-0 flex-1 text-3xl font-semibold text-foreground" style={{ numberOfLines: 1 }}>
          {title()}
        </Text>
        <If when={!editing()}>
          <Menu popupClass={menuClass}
            trigger={<GlassIconButton symbol="plus" label="新建" testID="collections-add" />}>
            <If when={isDetail()} else={
              <CollectionMenuAction label="新建集合" icon="folder.badge.plus"
                onSelect={() => collectionDraft.set({ id: "", name: "" })} />
            }>
              <CollectionMenuAction label="添加常用文字" icon="square.and.pencil"
                onSelect={() => draft.set({ id: "", title: "", text: "", collectionId: selected() || undefined })} />
              <If when={currentCollection()}>
                {(collection) => <CollectionMenuAction label="编辑集合" icon="pencil"
                  onSelect={() => collectionDraft.set(collection())} />}
              </If>
            </If>
          </Menu>
        </If>
      </View>
      <If when={!editing() && !isDetail()}>
        <List each={[allContent, ...collections()]} keyExtractor={(item) => item.id} estimatedItemSize={64}
          class="flex-1" contentClass="pb-24" testID="collections-list"
          onRefresh={() => void run(loadCollections)} refreshing={busy()}
          footer={() => (
            <If when={collectionFailed()}>
              <View class="mx-5 mt-2">
                <Action label="重试" onPress={() => void run(loadCollections)} disabled={busy()} />
              </View>
            </If>
          )}>
          {(collection) => <CollectionRow collection={collection()} onOpen={() => openCollection(collection().id)} />}
        </List>
      </If>
      <If when={!editing() && isDetail()}>
        <List each={items()} keyExtractor={(item) => item.id} estimatedItemSize={80}
          class="flex-1" contentClass="pb-24" testID="collection-contents"
          onRefresh={() => void run(() => loadSnippets())} refreshing={busy()} onLoadMore={loadMore}
          footer={() => (
            <If when={listFailed() || cursor() !== undefined}>
              <View class="mx-5 mt-2">
                <Action label={listFailed() ? "重试" : "载入更多"} disabled={busy()}
                  onPress={() => void run(() => loadSnippets(cursor()))} />
              </View>
            </If>
          )}
          empty={() => (
            <If when={!busy()}>
              <Text class="px-5 py-10 text-center text-muted-foreground">
                {listFailed() ? "无法读取集合内容" : "还没有内容"}
              </Text>
            </If>
          )}>
          {(item) => <SnippetRow item={item()} onOpen={() => openSnippet(item().id)} onCopy={() => copySnippet(item().id)} />}
        </List>
      </If>
      <If when={collectionDraft()}>
        <Scroll class="flex-1" keyboardDismissMode="on-drag">
          <View class="gap-3 px-5 pb-24">
            <Text class="font-semibold text-foreground">集合名称</Text>
            <Input value={collectionDraft()?.name ?? ""} placeholder="例如工作或旅行" accessibilityLabel="集合名称"
              class={fieldClass}
              onChange={({ value }) => collectionDraft.update((entry) => entry && { ...entry, name: value })} />
            <View class="flex-row items-center gap-2">
              <CollectionIcon icon={collectionDraft()?.icon?.trim() || "folder"} class="h-5 w-5" />
              <Text class="font-semibold text-foreground">图标</Text>
            </View>
            <View class="flex-row flex-wrap gap-2">
              <Each of={collectionIcons}>
                {(preset) => (
                  <View role="button" accessibilityLabel={preset().label}
                    accessibilityState={{ selected: (collectionDraft()?.icon || "folder") === preset().icon }}
                    class={`h-11 w-11 items-center justify-center rounded-xl ${(collectionDraft()?.icon || "folder") === preset().icon ? "bg-accent" : "bg-card"}`}
                    onPress={() => collectionDraft.update((entry) => entry && { ...entry, icon: preset().icon })}>
                    <CollectionIcon icon={preset().icon} class="h-5 w-5" />
                  </View>
                )}
              </Each>
            </View>
            <Input value={collectionIcons.some(({ icon }) => icon === collectionDraft()?.icon) ? "" : collectionDraft()?.icon ?? ""}
              placeholder="或输入一个 emoji，例如 🌿" accessibilityLabel="自定义 emoji" class={fieldClass}
              onChange={({ value }) => collectionDraft.update((entry) => entry && { ...entry, icon: value })} />
            <Action label="保存集合" tone="primary" onPress={saveCollection} disabled={busy() || !collectionDraft()?.name.trim()} />
            <If when={collectionDraft()?.id}>
              {(id) => <Action label="删除集合" tone="danger" onPress={() => removeCollection(id())} disabled={busy()} />}
            </If>
          </View>
        </Scroll>
      </If>
      <If when={draft()}>
        <Scroll class="flex-1" keyboardDismissMode="on-drag">
          <View class="gap-3 px-5 pb-24">
            <Text class="font-semibold text-foreground">标题（可选）</Text>
            <Input value={draft()?.title ?? ""} placeholder="例如配送地址" accessibilityLabel="标题"
              class={fieldClass} onChange={({ value }) => draft.update((entry) => entry && { ...entry, title: value })} />
            <If when={draft()?.kind === "image"} else={
              <>
                <Text class="font-semibold text-foreground">正文</Text>
                <Input multiline value={draft()?.text ?? ""} placeholder="输入要粘贴的常用文字" accessibilityLabel="正文"
                  class="min-h-[140px] rounded-xl bg-card px-4 py-2 text-base text-foreground"
                  onChange={({ value }) => draft.update((entry) => entry && { ...entry, text: value })} />
              </>
            }>
              <ClipboardImage clipID={draft()?.id ?? ""} thumbnail={false} snippet={true}
                class="h-60 w-full overflow-hidden rounded-2xl bg-muted" />
            </If>
            <If when={collections().length > 0}>
              <Text class="font-semibold text-foreground">所属集合</Text>
              <View class="flex-row flex-wrap gap-2">
                <Action label="未分组" tone={draft()?.collectionId ? "quiet" : "primary"}
                  onPress={() => draft.update((entry) => entry && { ...entry, collectionId: undefined })} />
                <Each of={collections()}>
                  {(collection) => <Action label={collection().name}
                    leading={<CollectionIcon icon={collection().icon ?? "folder"} class="h-4 w-4" />}
                    tone={draft()?.collectionId === collection().id ? "primary" : "quiet"}
                    onPress={() => draft.update((entry) => entry && { ...entry, collectionId: collection().id })} />}
                </Each>
              </View>
            </If>
            <Action label="保存" tone="primary" onPress={save}
              disabled={busy() || (draft()?.kind !== "image" && !draft()?.text.trim())} />
            <If when={draft()?.id}>
              {(id) => <Action label="删除" tone="danger" onPress={() => remove(id())} disabled={busy()} />}
            </If>
          </View>
        </Scroll>
      </If>
    </>
  );
}
