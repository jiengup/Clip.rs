import { Text, View, type JSX } from "nsh";
import { AlertDialog } from "nsh/base";
import type { Status } from "./bridge";

export function Action(props: {
  label: string;
  onPress: () => void;
  tone?: "primary" | "quiet" | "danger";
  disabled?: boolean;
  testID?: string;
}): JSX.Element {
  const background = () => props.tone === "primary" ? "bg-primary" : "bg-muted";
  const foreground = () => props.tone === "primary" ? "text-primary-foreground"
    : props.tone === "danger" ? "text-destructive" : "text-foreground";
  return (
    <View
      accessibilityLabel={props.label}
      accessibilityState={{ disabled: props.disabled }}
      role="button"
      testID={props.testID}
      onPress={() => { if (!props.disabled) props.onPress(); }}
      class={`min-h-11 items-center justify-center rounded-xl px-4 py-2.5 active:opacity-70 ${background()} ${props.disabled ? "opacity-50" : ""}`}
    >
      <Text class={`text-sm font-semibold ${foreground()}`}>{props.label}</Text>
    </View>
  );
}

export function PageTitle(props: { title: string; onBack: () => void }): JSX.Element {
  return (
    <View class="flex-row items-center gap-4 px-5 pb-3 pt-3">
      <Action label="历史" onPress={props.onBack} testID="go-back" />
      <Text role="header" class="flex-1 text-2xl font-semibold text-foreground">{props.title}</Text>
    </View>
  );
}

export function StatusLine(props: { status: Status }): JSX.Element {
  return (
    <View
      role={props.status.level === "error" ? "alert" : "text"}
      class="mx-5 mb-3 rounded-xl bg-muted px-3 py-2"
    >
      <Text class={`text-sm ${props.status.level === "error" ? "text-destructive" : "text-foreground"}`}>
        {props.status.message}
      </Text>
    </View>
  );
}

export async function confirmDelete(title: string, description: string): Promise<boolean> {
  const result = await AlertDialog.show({
    title,
    description,
    actions: [
      { id: "cancel", label: "取消", role: "cancel" },
      { id: "delete", label: "删除", role: "destructive" },
    ],
  });
  return result.action === "delete";
}

const savedAtFormatter = new Intl.DateTimeFormat("zh-CN", {
  dateStyle: "medium",
  timeStyle: "short",
});

export function formatSavedAt(time: number): string {
  return savedAtFormatter.format(time);
}
