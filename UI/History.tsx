import { List, Text, View, type JSX } from "nsh";
import { Input } from "nsh/base";
import { ClipboardImage, ClipboardPasteButton, type ClipSummary, type Filter } from "./bridge";
import { Action, formatSavedAt } from "./components";

const filters: { id: Filter; label: string }[] = [
  { id: "all", label: "全部" },
  { id: "text", label: "文本" },
  { id: "image", label: "图片" },
];

function HistoryRow(props: { item: ClipSummary; onOpen: () => void }): JSX.Element {
  return (
    <View
      role="button"
      onPress={props.onOpen}
      accessibilityLabel={`${props.item.kind === "text" ? props.item.preview : "图片"}，${formatSavedAt(props.item.savedAt)}`}
      class="mx-5 mb-2 min-h-[76px] flex-row items-center gap-3 rounded-2xl border border-border bg-card p-3 active:bg-accent"
    >
      <If when={props.item.kind === "image"} else={
        <View class="h-12 w-12 items-center justify-center rounded-xl bg-accent">
          <Text class="text-base font-semibold text-accent-foreground">Aa</Text>
        </View>
      }>
        <ClipboardImage clipID={props.item.id} thumbnail={true} class="h-12 w-12 overflow-hidden rounded-xl bg-muted" />
      </If>
      <View class="min-w-0 flex-1 gap-1">
        <Text style={{ numberOfLines: 2 }} class="text-base font-medium text-card-foreground">
          {props.item.kind === "image" ? "图片" : props.item.preview}
        </Text>
        <Text style={{ numberOfLines: 1 }} class="text-xs text-muted-foreground">{formatSavedAt(props.item.savedAt)}</Text>
      </View>
      <Text class="text-xl text-muted-foreground">›</Text>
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
  onSettings: () => void;
  onRefresh: () => void;
  onMore: () => void;
}): JSX.Element {
  const searchActive = () => props.query.length > 0 || props.filter !== "all";
  return (
    <>
      <View class="gap-3 px-5 pb-4 pt-3">
        <View class="flex-row items-center justify-between gap-3">
          <Text role="header" class="flex-1 text-3xl font-semibold text-foreground">剪贴板历史</Text>
          <Action label="设置" onPress={props.onSettings} testID="open-settings" />
        </View>
        <View class="min-h-12 flex-row items-center gap-2 rounded-xl border border-border bg-card pl-3 pr-1">
          <Input
            accessibilityLabel="搜索历史"
            role="search"
            placeholder="搜索历史"
            value={props.query}
            onChange={({ value }) => props.onQuery(value)}
            autoCapitalize="none"
            autoCorrect={false}
            returnKeyType="search"
            testID="history-search"
            class="min-h-12 flex-1 text-base text-foreground"
          />
          <If when={props.query}>
            <Action label="清除" onPress={() => props.onQuery("")} />
          </If>
        </View>
        <View class="flex-row flex-wrap items-center justify-between gap-2">
          <View role="tablist" class="flex-row gap-1 rounded-xl bg-muted p-1">
            <Each of={filters}>
              {(filter) => (
                <View
                  role="tab"
                  accessibilityState={{ selected: filter().id === props.filter }}
                  onPress={() => props.onFilter(filter().id)}
                  testID={`filter-${filter().id}`}
                  class={`min-h-11 items-center justify-center rounded-lg px-2.5 ${filter().id === props.filter ? "bg-card" : "active:bg-accent"}`}
                >
                  <Text class="text-sm font-medium text-foreground">{filter().label}</Text>
                </View>
              )}
            </Each>
          </View>
          <ClipboardPasteButton class="h-12 w-[112px]" />
        </View>
      </View>
      <If when={props.items.length > 0} else={
        <View class="flex-1 items-center justify-center gap-3 px-8 pb-8">
          <Text class="text-center text-xl font-semibold text-foreground">
            {props.failed ? "无法读取历史" : props.loading ? "正在读取历史" : searchActive() ? "没有匹配的条目" : "剪贴板历史为空"}
          </Text>
          <If when={!props.loading && !props.failed && !searchActive()}>
            <Text class="text-center text-base text-muted-foreground">复制一段文字或图片，再点击上方的「粘贴」。</Text>
            <Action label="设置键盘" onPress={props.onSettings} />
          </If>
          <If when={props.failed}>
            <Action label="重试" onPress={props.onRefresh} />
          </If>
        </View>
      }>
        <List
          each={props.items}
          keyExtractor={(item) => item.id}
          estimatedItemSize={84}
          class="flex-1"
          contentStyle={{ paddingBottom: 20 }}
          keyboardDismissMode="on-drag"
          onLoadMore={props.onMore}
          onRefresh={props.onRefresh}
          refreshing={props.loading}
          testID="history-list"
          footer={() => (
            <If when={props.hasMore}>
              <View class="mx-5 mt-2">
                <Action
                  label={props.loading ? "正在读取" : "加载更早的记录"}
                  disabled={props.loading}
                  onPress={props.onMore}
                />
              </View>
            </If>
          )}
        >
          {(item) => <HistoryRow item={item()} onOpen={() => props.onOpen(item().id)} />}
        </List>
      </If>
    </>
  );
}
