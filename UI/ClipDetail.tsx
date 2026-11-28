import { Scroll, signal, Text, View, type JSX } from "nsh";
import { Input } from "nsh/base";
import { ClipboardImage, hasNativeUI, NativeSelectableText, type ClipDetail as Detail, type CopyFormat } from "./bridge";
import { Action, formatSavedAt, PageTitle } from "./components";

export function ClipDetail(props: {
  item: Detail;
  editing: boolean;
  busy: boolean;
  onBack: () => void;
  onEdit: () => void;
  onSave: (title: string, text?: string) => void;
  onCopy: (format?: CopyFormat) => void;
  onAdd: () => void;
  onDelete: () => void;
}): JSX.Element {
  const isImage = () => props.item.kind === "image";
  const title = signal(props.item.title ?? "");
  const text = signal(props.item.text ?? "");

  function beginEdit() {
    title.set(props.item.title ?? "");
    text.set(props.item.text ?? "");
    props.onEdit();
  }

  return (
    <>
      <PageTitle title={props.editing ? "编辑历史" : props.item.title || (isImage() ? "图片" : "文本")} onBack={props.onBack} />
      <Scroll class="flex-1" keyboardDismissMode="on-drag">
        <View class="gap-4 px-5 pb-8 pt-2">
          <View class="flex-row flex-wrap items-center justify-between gap-2">
            <Text class="text-sm text-muted-foreground">{`保存于 ${formatSavedAt(props.item.savedAt)}`}</Text>
            <If when={isImage() && props.item.width && props.item.height}>
              <Text class="text-sm text-muted-foreground">{`${props.item.width} × ${props.item.height}`}</Text>
            </If>
          </View>
          <If when={isImage()}>
            <ClipboardImage clipID={props.item.id} thumbnail={false} class="h-[280px] w-full overflow-hidden rounded-2xl bg-muted" />
          </If>
          <If when={props.editing} else={
            <>
              <If when={!isImage()}>
                <View class="rounded-2xl bg-card p-4">
                  <If when={hasNativeUI} else={
                    <View selectable><Text class="text-base text-card-foreground">{props.item.text}</Text></View>
                  }>
                    <NativeSelectableText class="w-full" body={props.item.text ?? ""} />
                  </If>
                </View>
              </If>
              <View class="flex-row flex-wrap gap-2">
                <Action label={isImage() ? "复制图片" : "复制"} onPress={() => props.onCopy()} disabled={props.busy} tone="primary" testID="copy-item" />
                <If when={isImage()}>
                  <Action label="复制为 PNG" onPress={() => props.onCopy("png")} disabled={props.busy} />
                </If>
                <Action label="编辑" onPress={beginEdit} disabled={props.busy} testID="edit-item" />
                <Action label="添加到集合" onPress={props.onAdd} disabled={props.busy} testID="add-item" />
                <Action label="删除" onPress={props.onDelete} disabled={props.busy} tone="danger" testID="delete-item" />
              </View>
            </>
          }>
            <View class="gap-2">
              <Text class="text-sm font-medium text-foreground">标题</Text>
              <Input
                accessibilityLabel="历史标题"
                placeholder="可选"
                value={title()}
                onChange={({ value }) => title.set(value)}
                class="min-h-12 rounded-xl bg-card px-4 text-base text-foreground"
              />
            </View>
            <If when={!isImage()}>
              <View class="gap-2">
                <Text class="text-sm font-medium text-foreground">正文</Text>
                <Input
                  multiline
                  accessibilityLabel="历史正文"
                  value={text()}
                  onChange={({ value }) => text.set(value)}
                  class="min-h-[160px] rounded-xl bg-card p-4 text-base text-foreground"
                />
              </View>
            </If>
            <Action label="保存修改" onPress={() => props.onSave(title().trim(), isImage() ? undefined : text())} disabled={props.busy || (!isImage() && !text().trim())} tone="primary" testID="save-history-edit" />
          </If>
        </View>
      </Scroll>
    </>
  );
}
