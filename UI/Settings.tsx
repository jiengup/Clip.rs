import { Scroll, Text, View, type JSX } from "nsh";
import { Switch } from "nsh/base";
import type { Settings as Values } from "./bridge";
import { Action, PageTitle } from "./components";

function Toggle(props: {
  title: string;
  description: string;
  checked: boolean;
  disabled: boolean;
  onChange: (checked: boolean) => void;
}): JSX.Element {
  return (
    <View class="min-h-16 flex-row items-center gap-4 px-4 py-3">
      <View class="min-w-0 flex-1 gap-1">
        <Text class="text-base font-medium text-card-foreground">{props.title}</Text>
        <Text class="text-sm text-muted-foreground">{props.description}</Text>
      </View>
      <Switch
        accessibilityLabel={props.title}
        checked={props.checked}
        disabled={props.disabled}
        onChange={({ checked }) => props.onChange(checked)}
        hitSlop={9}
        trackClass="h-7 w-12 rounded-full bg-muted p-1 checked:bg-primary"
        thumbClass="h-5 w-5 rounded-full bg-card checked:translate-x-5"
      />
    </View>
  );
}

export function Settings(props: {
  values?: Values;
  busy: boolean;
  onBack: () => void;
  onUpdate: (values: Partial<Values>) => void;
  onOpenSettings: () => void;
  onClear: () => void;
  onReload: () => void;
}): JSX.Element {
  return (
    <>
      <PageTitle title="设置" onBack={props.onBack} />
      <Scroll class="flex-1">
        <View class="gap-5 px-5 pb-6">
          <View class="gap-3 rounded-2xl border border-border bg-card p-4">
            <Text role="header" class="text-lg font-semibold text-card-foreground">添加键盘</Text>
            <Text class="text-sm text-muted-foreground">在系统设置中打开「通用 → 键盘 → 键盘 → 添加新键盘」，选择 ClipHistory。</Text>
            <Text class="text-sm text-muted-foreground">要从键盘收录，请在 ClipHistory 键盘设置中开启「允许完全访问」。如果系统询问是否允许从其他 App 粘贴，请按需授权。</Text>
            <View class="self-start">
              <Action label="打开系统设置" onPress={props.onOpenSettings} />
            </View>
          </View>
          <View class="gap-2">
            <Text role="header" class="text-sm font-semibold text-muted-foreground">自动收录</Text>
            <View class="rounded-2xl border border-border bg-card">
              <If when={props.values} else={
                <View class="gap-2 p-4">
                  <Text class="text-sm text-muted-foreground">正在等待本机设置</Text>
                  <Action label="重新读取" onPress={props.onReload} disabled={props.busy} />
                </View>
              }>
                {(values) => (
                  <>
                    <Toggle
                      title="切到键盘时收录"
                      description="收录当时还在系统剪贴板里的内容。"
                      checked={values().keyboardAutoCapture}
                      disabled={props.busy}
                      onChange={(keyboardAutoCapture) => props.onUpdate({ keyboardAutoCapture })}
                    />
                    <View class="mx-4 h-px bg-border" />
                    <Toggle
                      title="打开主 App 时收录"
                      description="返回 ClipHistory 时读取当前剪贴板。"
                      checked={values().appAutoCapture}
                      disabled={props.busy}
                      onChange={(appAutoCapture) => props.onUpdate({ appAutoCapture })}
                    />
                  </>
                )}
              </If>
            </View>
          </View>
          <View class="gap-2">
            <Text role="header" class="text-sm font-semibold text-muted-foreground">本机历史</Text>
            <View class="items-start gap-3 rounded-2xl border border-border bg-card p-4">
              <Text class="text-sm text-muted-foreground">历史保存在这台 iPhone 上，保留到你主动删除。</Text>
              <Action label="清空历史" onPress={props.onClear} disabled={props.busy} tone="danger" testID="clear-history" />
            </View>
          </View>
        </View>
      </Scroll>
    </>
  );
}
