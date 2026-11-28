import { createAnimatedValue, effect, List, signal, Text, View, type JSX } from "nsh";
import { AlertDialog, Input } from "nsh/base";
import { ClipboardImage, ClipboardPasteButton, CollectionIcon, type ClipSummary, type Filter } from "./bridge";
import { Action, formatSavedAt, glassStyle } from "./components";

const filters: { id: Filter; label: string }[] = [
  { id: "all", label: "全部" },
  { id: "text", label: "文本" },
  { id: "image", label: "图片" },
];

const editWidth = 148;
const deleteWidth = 74;
const rowActions = [
  { name: "edit", label: "编辑", icon: "pencil" },
  { name: "add", label: "添加到集合", icon: "folder.badge.plus" },
  { name: "delete", label: "删除", icon: "trash" },
] as const;

type RowAction = typeof rowActions[number]["name"];
type Revealed = { id: string; offset: number };

function SwipeAction(props: {
  action: typeof rowActions[number];
  itemID: string;
  onPress: () => void;
}): JSX.Element {
  const label = () => props.action.name === "add" ? "添加" : props.action.label;
  return (
    <View
      class={`items-center justify-center gap-1 active:opacity-75 ${props.action.name === "edit" ? "bg-[#006bd6]" : props.action.name === "add" ? "bg-[#536271]" : "bg-[#d32525]"}`}
      style={{ width: deleteWidth }}
      role="button"
      accessibilityLabel={props.action.label}
      testID={`history-${props.action.name}-${props.itemID}`}
      onPress={props.onPress}
    >
      <CollectionIcon icon={props.action.icon} tint="white" class="h-[19px] w-[19px]" />
      <Text class="text-xs font-semibold text-white">{label()}</Text>
    </View>
  );
}

function HistoryRow(props: {
  item: ClipSummary;
  revealed?: Revealed | undefined;
  onReveal: (value?: Revealed) => void;
  onOpen: () => void;
  onAction: (action: RowAction) => void;
}): JSX.Element {
  const [edit, add, remove] = rowActions;
  const settled = () => props.revealed?.id === props.item.id ? props.revealed.offset : 0;
  const horizontal = createAnimatedValue(settled());
  const offset = horizontal.interpolate({ inputRange: [-deleteWidth, editWidth], outputRange: [-deleteWidth, editWidth] });
  let lastSettled = settled();
  effect(() => {
    const current = settled();
    if (current === lastSettled) return;
    lastSettled = current;
    void horizontal.timing(current, { duration: 150 });
  });

  function run(action: RowAction) {
    props.onReveal();
    props.onAction(action);
  }

  async function showActions() {
    const result = await AlertDialog.show({
      title: "历史操作",
      presentation: "actionSheet",
      actions: [
        ...rowActions.map(({ name, label }) => ({
          id: name, label, role: name === "delete" ? "destructive" as const : "default" as const,
        })),
        { id: "cancel", label: "取消", role: "cancel" },
      ],
    });
    const action = rowActions.find(({ name }) => name === result.action);
    if (action) run(action.name);
  }

  const label = () => props.item.title || (props.item.kind === "image" ? "图片" : props.item.preview);
  return (
    <View class="relative mx-4 mb-1.5 overflow-hidden rounded-2xl bg-card">
      <View
        class="absolute bottom-0 left-0 top-0 flex-row"
        accessibilityElementsHidden={settled() <= 0}
        style={{ pointerEvents: settled() > 0 ? "auto" : "none" }}
      >
        <SwipeAction action={edit} itemID={props.item.id} onPress={() => run("edit")} />
        <SwipeAction action={add} itemID={props.item.id} onPress={() => run("add")} />
      </View>
      <View
        class="absolute bottom-0 right-0 top-0 flex-row"
        accessibilityElementsHidden={settled() >= 0}
        style={{ pointerEvents: settled() < 0 ? "auto" : "none" }}
      >
        <SwipeAction action={remove} itemID={props.item.id} onPress={() => run("delete")} />
      </View>
      <View
        pan={{ x: horizontal }}
        panActivation={{ activeOffsetX: 10, failOffsetY: 8 }}
        onPanStart={() => { if (!settled()) props.onReveal(); }}
        onPanEnd={({ cancelled, translation, value }) => {
          const position = value?.x ?? settled() + translation.x;
          const revealed = cancelled ? settled() : position > 48 ? editWidth : position < -36 ? -deleteWidth : 0;
          lastSettled = revealed;
          props.onReveal(revealed ? { id: props.item.id, offset: revealed } : undefined);
          void horizontal.timing(revealed, { duration: 150 });
        }}
        role="button"
        onPress={() => settled() ? props.onReveal() : props.onOpen()}
        onLongPress={() => void showActions()}
        accessibilityLabel={`${label()}，${formatSavedAt(props.item.savedAt)}`}
        accessibilityActions={rowActions.map(({ name, label }) => ({ name, label }))}
        onAccessibilityAction={({ actionName }) => {
          const action = rowActions.find(({ name }) => name === actionName);
          if (action) run(action.name);
        }}
        testID={`history-row-${props.item.id}`}
        class="h-20 flex-row items-center gap-3 bg-card px-4 active:bg-muted"
        style={{ transform: [{ translateX: offset }] }}
      >
        <If when={props.item.kind === "image"}>
          <ClipboardImage clipID={props.item.id} thumbnail={true} class="h-14 w-14 shrink-0 overflow-hidden rounded-xl bg-muted" />
        </If>
        <View class="min-w-0 flex-1 gap-1">
          <Text style={{ numberOfLines: 2 }} class="text-base font-medium text-card-foreground">{label()}</Text>
          <Text style={{ numberOfLines: 1 }} class="text-xs text-muted-foreground">{formatSavedAt(props.item.savedAt)}</Text>
        </View>
        <CollectionIcon icon="chevron.right" tint="secondary" class="h-3 w-3 shrink-0" />
      </View>
    </View>
  );
}

export function History(props: {
  items: ClipSummary[];
  query: string;
  filter: Filter;
  loading: boolean;
  hasMore: boolean;
  failed: boolean;
  onFilter: (filter: Filter) => void;
  onQuery: (query: string) => void;
  onOpen: (id: string) => void;
  onEdit: (id: string) => void;
  onAdd: (id: string) => void;
  onDelete: (id: string) => void;
  onRefresh: () => void;
  onMore: () => void;
}): JSX.Element {
  const revealed = signal<Revealed>();
  const searchActive = () => props.query.length > 0 || props.filter !== "all";
  return (
    <>
      <View class="gap-3 px-5 pb-3 pt-3">
        <View class="flex-row items-center justify-between">
          <Text role="header" class="text-[34px] font-bold text-foreground">历史</Text>
          <View class="h-11 w-11 shrink-0 rounded-full" style={glassStyle}>
            <ClipboardPasteButton class="h-11 w-11" />
          </View>
        </View>
        <View class="min-h-11 flex-row items-center gap-2 rounded-xl bg-muted px-3">
          <CollectionIcon icon="magnifyingglass" tint="secondary" class="h-4 w-4 shrink-0" />
          <Input
            accessibilityLabel="搜索历史"
            role="search"
            placeholder="搜索历史"
            value={props.query}
            onChange={({ value }) => { revealed.set(undefined); props.onQuery(value); }}
            autoCapitalize="none"
            autoCorrect={false}
            returnKeyType="search"
            testID="history-search"
            class="min-h-11 flex-1 text-base text-foreground"
          />
          <If when={props.query}>
            <View role="button" accessibilityLabel="清除搜索" onPress={() => props.onQuery("")} class="h-11 w-9 items-center justify-center">
              <CollectionIcon icon="xmark.circle.fill" tint="secondary" class="h-4 w-4" />
            </View>
          </If>
        </View>
        <View role="tablist" class="flex-row items-stretch rounded-xl bg-muted p-1">
          <Each of={filters}>
            {(filter) => (
              <View
                role="tab"
                accessibilityState={{ selected: filter().id === props.filter }}
                onPress={() => { revealed.set(undefined); props.onFilter(filter().id); }}
                testID={`filter-${filter().id}`}
                class={`min-h-9 flex-1 items-center justify-center rounded-lg ${filter().id === props.filter ? "bg-card" : "active:bg-accent"}`}
              >
                <Text class="text-sm font-medium text-foreground">{filter().label}</Text>
              </View>
            )}
          </Each>
        </View>
      </View>
      <If when={props.items.length > 0} else={
        <View class="flex-1 items-center justify-center gap-3 px-8 pb-20">
          <CollectionIcon icon={searchActive() ? "magnifyingglass" : "list.clipboard"} tint="secondary" class="h-9 w-9" />
          <Text class="text-center text-xl font-semibold text-foreground">
            {props.failed ? "无法读取历史" : props.loading ? "正在读取历史" : searchActive() ? "没有匹配的条目" : "剪贴板历史为空"}
          </Text>
          <If when={!props.loading && !props.failed && !searchActive()}>
            <Text class="text-center text-sm text-muted-foreground">复制文字或图片，然后点右上角的剪贴板。</Text>
          </If>
          <If when={props.failed}>
            <Action label="重试" onPress={props.onRefresh} />
          </If>
        </View>
      }>
        <List
          each={props.items}
          keyExtractor={(item) => item.id}
          estimatedItemSize={86}
          class="flex-1"
          contentStyle={{ paddingBottom: 96 }}
          keyboardDismissMode="on-drag"
          onLoadMore={props.onMore}
          onRefresh={props.onRefresh}
          refreshing={props.loading}
          testID="history-list"
          footer={() => (
            <If when={props.hasMore}>
              <View class="mx-5 mt-2">
                <Action label={props.loading ? "正在读取" : "加载更早的记录"} disabled={props.loading} onPress={props.onMore} />
              </View>
            </If>
          )}
        >
          {(item) => (
            <HistoryRow
              item={item()}
              revealed={revealed()}
              onReveal={(value) => revealed.set(value)}
              onOpen={() => props.onOpen(item().id)}
              onAction={(action) => ({ edit: props.onEdit, add: props.onAdd, delete: props.onDelete })[action](item().id)}
            />
          )}
        </List>
      </If>
    </>
  );
}
