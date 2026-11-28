import { fontScale, Text, View, type JSX } from "nsh";
import { AlertDialog, Input, Switch } from "nsh/base";
import { CollectionIcon, hasNativeUI, NativeMenuButton, NativeSwitch, type Status } from "./bridge";

export const glassStyle = { glassEffect: "regular", backdropFilter: "blur(22px)" } as const;

export function GlassIconButton(props: {
  symbol: string;
  label: string;
  onPress?: () => void;
  testID?: string;
}): JSX.Element {
  if (hasNativeUI && props.onPress) {
    return <NativeMenuButton class="h-12 w-12 shrink-0" icon={props.symbol} label={props.label}
      testID={props.testID} onSelect={() => props.onPress?.()} />;
  }
  return (
    <View
      class="h-11 w-11 shrink-0 items-center justify-center rounded-full active:opacity-70"
      style={glassStyle}
      role="button"
      accessibilityLabel={props.label}
      testID={props.testID}
      onPress={props.onPress}
    >
      <CollectionIcon icon={props.symbol} class="h-5 w-5" />
    </View>
  );
}

export function LargeTitle(props: { label: string }): JSX.Element {
  return <Text role="header" class="min-w-0 flex-1 font-bold text-foreground" style={{ fontSize: 34 * fontScale() }}>{props.label}</Text>;
}

export function SearchField(props: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  testID: string;
}): JSX.Element {
  return (
    <View class="min-h-11 flex-row items-center gap-2 rounded-2xl bg-muted pl-3">
      <CollectionIcon icon="magnifyingglass" tint="secondary" class="h-4 w-4 shrink-0" />
      <Input
        accessibilityLabel={props.label}
        role="search"
        placeholder={props.label}
        value={props.value}
        onChange={({ value }) => props.onChange(value)}
        autoCapitalize="none"
        autoCorrect={false}
        returnKeyType="search"
        testID={props.testID}
        class="min-h-11 flex-1 pr-3 text-base text-foreground"
      />
      <If when={props.value}>
        <View role="button" accessibilityLabel="清除搜索" onPress={() => props.onChange("")} class="h-11 w-11 items-center justify-center">
          <CollectionIcon icon="xmark.circle.fill" tint="secondary" class="h-4 w-4" />
        </View>
      </If>
    </View>
  );
}

export function SettingsCard(props: { title: string; children: JSX.Element }): JSX.Element {
  return (
    <View class="gap-2.5">
      <Text role="header" class="px-1 font-semibold text-foreground" style={{ fontSize: 22 * fontScale() }}>{props.title}</Text>
      <View class="overflow-hidden rounded-2xl bg-card">{props.children}</View>
    </View>
  );
}

export function SettingsSwitch(props: {
  label: string;
  checked: boolean;
  disabled: boolean;
  onChange: (checked: boolean) => void;
}): JSX.Element {
  if (hasNativeUI) {
    return <NativeSwitch class="h-8 w-[52px] shrink-0" label={props.label} checked={props.checked}
      disabled={props.disabled} onChange={({ checked }) => props.onChange(checked)} />;
  }
  return <Switch accessibilityLabel={props.label} checked={props.checked} disabled={props.disabled}
    onChange={({ checked }) => props.onChange(checked)} hitSlop={9}
    trackClass="h-7 w-12 rounded-full bg-muted p-1 checked:bg-primary"
    thumbClass="h-5 w-5 rounded-full bg-card checked:translate-x-5" />;
}

export function Action(props: {
  label: string;
  leading?: JSX.Element;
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
      class={`min-h-11 flex-row items-center justify-center gap-2 rounded-xl px-4 py-2.5 active:opacity-70 ${background()} ${props.disabled ? "opacity-50" : ""}`}
    >
      {props.leading}
      <Text class={`text-sm font-semibold ${foreground()}`}>{props.label}</Text>
    </View>
  );
}

export function PageTitle(props: { title: string; onBack: () => void }): JSX.Element {
  return (
    <View class="flex-row items-center gap-4 px-5 pb-3 pt-3">
      <GlassIconButton symbol="chevron.left" label="返回历史" onPress={props.onBack} testID="go-back" />
      <Text role="header" class="flex-1 text-2xl font-bold text-foreground">{props.title}</Text>
    </View>
  );
}

export function StatusLine(props: { status: Status }): JSX.Element {
  return (
    <View
      role={props.status.level === "error" ? "alert" : "text"}
      class="flex-row items-center gap-2 rounded-[22px] px-4 py-3"
      style={glassStyle}
    >
      <CollectionIcon
        icon={props.status.level === "error" ? "exclamationmark.circle" : "info.circle"}
        class="h-4 w-4 shrink-0"
      />
      <Text class={`min-w-0 flex-1 text-sm ${props.status.level === "error" ? "text-destructive" : "text-foreground"}`}>
        {props.status.message}
      </Text>
    </View>
  );
}

export async function confirmDelete(title: string, description: string): Promise<boolean> {
  const result = await AlertDialog.show({
    title,
    description,
    presentation: "actionSheet",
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
