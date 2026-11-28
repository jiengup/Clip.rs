import { Scroll, Text, View, type JSX } from "nsh";
import type { Settings as Values, Status } from "./bridge";
import { Action, LargeTitle, SettingsCard, SettingsSwitch } from "./components";
import { HistoryMaintenance } from "./HistoryMaintenance";
import { Permissions } from "./Permissions";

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
        <Text class="text-xs text-muted-foreground">{props.description}</Text>
      </View>
      <SettingsSwitch label={props.title} checked={props.checked} disabled={props.disabled}
        onChange={props.onChange} />
    </View>
  );
}

export function Settings(props: {
  values?: Values;
  busy: boolean;
  onUpdate: (values: Partial<Values>) => void;
  onReload: () => void;
  onStatus?: (status: Status) => void;
}): JSX.Element {
  return (
    <Scroll class="flex-1">
      <View class="gap-6 px-5 pb-[88px] pt-3">
        <View class="min-h-12 flex-row items-center"><LargeTitle label="设置" /></View>
        <Permissions onStatus={props.onStatus} />
        <SettingsCard title="自动收录">
          <If when={props.values} else={
            <View class="gap-2 px-4 py-3">
              <Text class="text-sm text-muted-foreground">正在读取自动收录设置</Text>
              <Action label="重新读取" onPress={props.onReload} disabled={props.busy} />
            </View>
          }>
            {(values) => (
              <>
                <Toggle
                  title="切到键盘时收录"
                  description="收录当前剪贴板里的内容。"
                  checked={values().keyboardAutoCapture}
                  disabled={props.busy}
                  onChange={(keyboardAutoCapture) => props.onUpdate({ keyboardAutoCapture })}
                />
                <View class="mx-4 h-px bg-border" />
                <Toggle
                  title="主 App 前台收录"
                  description="Clip History 在前台时收录剪贴板里的内容。"
                  checked={values().appAutoCapture}
                  disabled={props.busy}
                  onChange={(appAutoCapture) => props.onUpdate({ appAutoCapture })}
                />
              </>
            )}
          </If>
        </SettingsCard>
        <HistoryMaintenance onStatus={props.onStatus} />
      </View>
    </Scroll>
  );
}
