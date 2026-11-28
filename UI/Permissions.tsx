import { cleanup, host, signal, Text, View, type JSX } from "nsh";
import { clipboard, CollectionIcon, errorStatus, type Permissions as ObservedPermissions, type Status } from "./bridge";

import { SettingsCard } from "./components";

const questions = [
  {
    key: "keyboard",
    field: "keyboardFullAccess",
    title: "允许完全访问",
    instructions: "系统设置 → App → Clip History → 键盘，打开「允许完全访问」。",
  },
  {
    key: "paste",
    field: "pasteFromOtherApps",
    title: "从其他 App 粘贴",
    instructions: "系统设置 → App → Clip History → 从其他 App 粘贴，选择「允许」。",
  },
] as const;

function observation(value: boolean | null | undefined) {
  if (value === true) return { label: "已授予", dot: "bg-green-600" };
  if (value === false) return { label: "未授予", dot: "bg-red-500" };
  return { label: "待验证", dot: "bg-yellow-500" };
}

export function Permissions(props: { onStatus?: (status: Status) => void }): JSX.Element {
  const permissions = signal<ObservedPermissions>();
  let request = 0;

  async function refresh() {
    const current = ++request;
    try {
      const values = await clipboard.readPermissions();
      if (current === request) permissions.set(values);
    } catch (error) {
      if (current === request) props.onStatus?.(errorStatus(error));
    }
  }

  async function open(permission: "keyboard" | "paste") {
    try {
      await clipboard.openPermission(permission);
    } catch (error) {
      props.onStatus?.(errorStatus(error));
    }
  }

  void refresh();
  cleanup(host.on("app.active", () => void refresh()));
  cleanup(host.on("permissions.changed", () => void refresh()));
  cleanup(() => { request++; });

  return (
    <SettingsCard title="权限">
      <Each of={questions}>
        {(item, index) => {
          const status = () => observation(permissions()?.[item().field]);
          return (
            <>
              <If when={index() > 0}><View class="mx-4 h-px bg-border" /></If>
              <View
                class="min-h-16 gap-1.5 px-4 py-3.5 active:bg-muted"
                role="button"
                testID={`permission-${item().key}`}
                accessibilityLabel={`${item().title}，${status().label}`}
                accessibilityHint={item().instructions}
                onPress={() => void open(item().key)}
              >
                <View class="min-h-6 flex-row items-center gap-2">
                  <View class={`h-2 w-2 shrink-0 rounded-full ${status().dot}`} />
                  <Text class="min-w-0 flex-1 text-base font-medium text-card-foreground">{item().title}</Text>
                  <Text class="text-sm text-muted-foreground">{status().label}</Text>
                  <CollectionIcon icon="chevron.right" tint="secondary" class="h-3 w-3" />
                </View>
                <Text class="pl-4 text-xs text-muted-foreground">{item().instructions}</Text>
              </View>
            </>
          );
        }}
      </Each>
    </SettingsCard>
  );
}
