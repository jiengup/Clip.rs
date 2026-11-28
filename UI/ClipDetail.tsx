import { Scroll, Text, View, type JSX } from "nsh";
import { ClipboardImage, type ClipDetail as Detail, type CopyFormat } from "./bridge";
import { Action, formatSavedAt, PageTitle } from "./components";

export function ClipDetail(props: {
  item: Detail;
  busy: boolean;
  onBack: () => void;
  onCopy: (format?: CopyFormat) => void;
  onDelete: () => void;
}): JSX.Element {
  const isImage = () => props.item.kind === "image";
  return (
    <>
      <PageTitle title={isImage() ? "图片" : "文本"} onBack={props.onBack} />
      <Scroll class="flex-1">
        <View class="gap-4 px-5 pb-6">
          <View class="flex-row flex-wrap items-center justify-between gap-2">
            <Text class="text-sm text-muted-foreground">{`保存于 ${formatSavedAt(props.item.savedAt)}`}</Text>
            <If when={isImage() && props.item.width && props.item.height}>
              <Text class="text-sm text-muted-foreground">{`${props.item.width} × ${props.item.height}`}</Text>
            </If>
          </View>
          <If when={isImage()} else={
            <View selectable class="rounded-2xl border border-border bg-card p-4">
              <Text class="text-base text-card-foreground">{props.item.text}</Text>
            </View>
          }>
            <ClipboardImage clipID={props.item.id} thumbnail={false} class="h-[340px] w-full overflow-hidden rounded-2xl bg-muted" />
          </If>
          <View class="flex-row flex-wrap gap-2">
            <Action label={isImage() ? "复制图片" : "复制"} onPress={() => props.onCopy()} disabled={props.busy} tone="primary" testID="copy-item" />
            <If when={isImage()}>
              <Action label="复制为 PNG" onPress={() => props.onCopy("png")} disabled={props.busy} />
            </If>
            <Action label="删除" onPress={props.onDelete} disabled={props.busy} tone="danger" testID="delete-item" />
          </View>
        </View>
      </Scroll>
    </>
  );
}
