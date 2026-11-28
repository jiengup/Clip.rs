import { cleanup, host, signal, Text, View, type JSX } from "nsh";
import { clipboard, CollectionIcon, errorStatus, type Permissions as ObservedPermissions, type Status } from "./bridge";

const questions = [
  {
    key: "keyboard",
    field: "keyboardFullAccess",
    title: "允许完全访问",
    instructions: "通用 → 键盘 → 键盘，添加 Clip History 并允许完全访问。",
  },
  {
    key: "paste",
    field: "pasteFromOtherApps",
    title: "从其他 App 粘贴",
    instructions: "App → Clip History → 从其他 App 粘贴，选择允许。",
  },
] as const;

function observation(value: boolean | null | undefined) {
  if (value === true) return "上次验证通过";
  return value === false ? "未允许" : "待验证";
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
    <View class="overflow-hidden rounded-2xl bg-card">
      <Text role="header" class="px-4 pt-4 text-lg font-semibold text-card-foreground">权限</Text>
      <Each of={questions}>
        {(item, index) => {
          const status = () => permissions()?.[item().field];
          const label = () => observation(status());
          return (
            <>
              <If when={index() > 0}><View class="mx-4 h-px bg-border" /></If>
              <View
                class="min-h-16 gap-1.5 px-4 py-3.5 active:bg-muted"
                role="button"
                testID={`permission-${item().key}`}
                accessibilityLabel={`${item().title}，${label()}`}
                accessibilityHint={item().instructions}
                onPress={() => void open(item().key)}
              >
                <View class="min-h-6 flex-row items-center gap-2">
                  <View class={`h-2 w-2 shrink-0 rounded-full ${status() === true ? "bg-green-600" : "bg-red-500"}`} />
                  <Text class="min-w-0 flex-1 text-base font-medium text-card-foreground">{item().title}</Text>
                  <Text class="text-sm text-muted-foreground">{label()}</Text>
                  <CollectionIcon icon="chevron.right" tint="secondary" class="h-3 w-3" />
                </View>
                <Text class="pl-4 text-xs text-muted-foreground">{item().instructions}</Text>
              </View>
            </>
          );
        }}
      </Each>
    </View>
  );
}
