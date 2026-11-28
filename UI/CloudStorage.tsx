import { cleanup, host, signal, Text, View, type JSX } from "nsh";
import { AlertDialog, Switch } from "nsh/base";
import { clipboard, errorStatus, type CloudStatus, type Status } from "./bridge";

export function CloudStorage(props: { onStatus?: (status: Status) => void }): JSX.Element {
  const status = signal<CloudStatus>();
  const busy = signal(false);
  let receivedUpdate = false;

  cleanup(host.on<CloudStatus>("cloud.changed", (value) => {
    receivedUpdate = true;
    status.set(value);
  }));

  void clipboard.cloudStatus().then((value) => {
    if (!receivedUpdate) status.set(value);
  }).catch((error) => props.onStatus?.(errorStatus(error)));

  async function change(enabled: boolean) {
    if (busy()) return;
    busy.set(true);
    try {
      if (enabled) {
        const result = await AlertDialog.show({
          presentation: "actionSheet",
          title: "开启 iCloud 存储？",
          description: "已保存的历史和集合将上传到你账户的 iCloud Drive，并与其他已开启的设备同步。",
          actions: [
            { id: "cancel", label: "取消", role: "cancel" },
            { id: "enable", label: "开启" },
          ],
        });
        if (result.action !== "enable") return;
      }
      status.set(await clipboard.setCloudEnabled(enabled));
    } catch (error) {
      props.onStatus?.(errorStatus(error));
    } finally {
      busy.set(false);
    }
  }

  const message = () => status()?.message || "正在读取同步状态…";
  const dot = () => status()?.phase === "synced" ? "bg-green-600"
      : status()?.enabled ? "bg-red-500" : "bg-muted-foreground";

  return (
    <View class="gap-1 px-4 pb-3 pt-1">
      <View class="min-h-11 flex-row items-center justify-between gap-4">
        <Text class="flex-1 text-base font-medium text-card-foreground">使用 iCloud 存储</Text>
        <Switch
          accessibilityLabel="使用 iCloud 存储"
          checked={status()?.enabled ?? false}
          disabled={busy() || status() === undefined}
          onChange={({ checked }) => void change(checked)}
          trackClass="h-7 w-12 rounded-full bg-muted p-1 checked:bg-primary"
          thumbClass="h-5 w-5 rounded-full bg-card checked:translate-x-5"
        />
      </View>
      <View class="flex-row items-center gap-2 pb-1">
        <View class={`h-2 w-2 shrink-0 rounded-full ${dot()}`} />
        <Text class="flex-1 text-xs text-muted-foreground">{message()}</Text>
      </View>
    </View>
  );
}
