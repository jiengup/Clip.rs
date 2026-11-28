import { cleanup, host, signal, Text, View, type JSX } from "nsh";
import { Collapsible, Input } from "nsh/base";
import { clipboard, CollectionIcon, errorStatus, type HistoryScope, type Status } from "./bridge";
import { CloudStorage } from "./CloudStorage";
import { Action, confirmDelete } from "./components";

const scopeNames: Record<HistoryScope, string> = {
  all: "全部",
  day: "一天以前",
  week: "一周以前",
  month: "一个月以前",
  year: "一年以前",
};

const number = new Intl.NumberFormat("zh-CN", { maximumFractionDigits: 1 });

function usageText(usage: { count: number; bytes: number } | undefined): string {
  if (!usage) return "—";
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  let bytes = usage.bytes;
  let unit = 0;
  while (bytes >= 1024 && unit < units.length - 1) {
    bytes /= 1024;
    unit++;
  }
  return `${number.format(usage.count)} 条 · ${number.format(bytes)} ${units[unit]}`;
}

function limit(value: string): number | undefined {
  if (value.trim() === "") return undefined;
  const parsed = Number(value);
  return /^\d+$/.test(value.trim()) && Number.isSafeInteger(parsed) && parsed > 0 ? parsed : NaN;
}

function UsageSection(props: {
  title: string;
  icon: string;
  id: string;
  usage?: { count: number; bytes: number };
  children: JSX.Element;
}): JSX.Element {
  const expanded = signal(false);
  return (
    <Collapsible open={expanded()} reveal content={props.children}>
      <View
        role="button"
        testID={props.id}
        accessibilityLabel={props.title}
        accessibilityValue={{ text: usageText(props.usage) }}
        accessibilityState={{ expanded: expanded() }}
        class="min-h-12 flex-row items-center gap-2.5 px-4 active:bg-muted"
        onPress={() => expanded.set(!expanded())}
      >
        <CollectionIcon icon={props.icon} class="h-5 w-5" />
        <Text class="min-w-0 flex-1 font-medium text-card-foreground">{props.title}</Text>
        <Text class="text-sm text-muted-foreground">{usageText(props.usage)}</Text>
        <CollectionIcon icon={expanded() ? "chevron.down" : "chevron.right"} tint="secondary" class="h-3 w-3" />
      </View>
    </Collapsible>
  );
}

export function HistoryMaintenance(props: { onStatus?: (status: Status) => void }): JSX.Element {
  const management = signal<Awaited<ReturnType<typeof clipboard.historyManagement>>>();
  const collections = signal<Awaited<ReturnType<typeof clipboard.collectionStorage>>>();
  const records = signal("");
  const days = signal("");
  const busy = signal(false);
  let request = 0;

  function inform(message: string, level: Status["level"]) {
    props.onStatus?.({ message, level });
  }

  async function reload(resetFields = false) {
    const current = ++request;
    const [history, collectionStorage] = await Promise.allSettled([
      clipboard.historyManagement(),
      clipboard.collectionStorage(),
    ]);
    if (current !== request) return;

    if (history.status === "fulfilled") {
      const response = history.value;
      management.set(response);
      if (resetFields) {
        records.set(response.retention.maxRecords?.toString() ?? "");
        days.set(response.retention.maxDays?.toString() ?? "");
      }
    }
    if (collectionStorage.status === "fulfilled") collections.set(collectionStorage.value);

    if (history.status === "rejected") props.onStatus?.(errorStatus(history.reason));
    else if (collectionStorage.status === "rejected") props.onStatus?.(errorStatus(collectionStorage.reason));
  }

  void reload(true);
  cleanup(host.on("history.changed", () => {
    if (!busy()) void reload(!management());
  }));
  cleanup(() => { request++; });

  async function run(action: () => Promise<void>) {
    if (busy()) return;
    busy.set(true);
    try {
      await action();
    } catch (error) {
      props.onStatus?.(errorStatus(error));
    } finally {
      busy.set(false);
    }
  }

  function save() {
    const maxRecords = limit(records());
    const maxDays = limit(days());
    if (Number.isNaN(maxRecords) || Number.isNaN(maxDays)) {
      inform("条数和天数必须是正整数，留空表示不限。", "error");
      return;
    }
    void run(async () => {
      if ((maxRecords !== undefined || maxDays !== undefined) &&
          !await confirmDelete("应用保留规则？", "超出条数或天数的历史会立即删除。")) return;
      await clipboard.setRetention({ maxRecords, maxDays });
      await reload(true);
      inform("保留规则已保存。", "info");
    });
  }

  function clean(scope: HistoryScope) {
    void run(async () => {
      const all = scope === "all";
      const title = all ? "清空历史？" : `清理「${scopeNames[scope]}」的历史？`;
      if (!await confirmDelete(title, "删除的历史无法恢复。集合内容会保留。")) return;
      if (all) await clipboard.clear();
      else await clipboard.cleanHistory(scope);
      await reload();
      inform(all ? "历史已清空。" : "已清理所选范围。", "info");
    });
  }

  return (
    <>
      <View class="overflow-hidden rounded-2xl bg-card">
        <Text role="header" class="px-4 pt-4 text-lg font-semibold text-card-foreground">存储</Text>
        <CloudStorage onStatus={props.onStatus} />
        <View class="mx-4 h-px bg-border" />
        <UsageSection title="历史" icon="clock" id="storage-history"
          usage={management()?.stats.find(({ scope }) => scope === "all")}>
          <View class="px-4 pb-2 pl-7">
            <If when={management() !== undefined} else={
              <Action label="重新读取历史统计" onPress={() => void reload(true)} />
            }>
              <Each of={management()?.stats ?? []} key={(stat) => stat.scope}>
                {(stat) => (
                  <View class="min-h-12 flex-row items-center gap-3 border-t border-border py-1">
                    <View class="min-w-0 flex-1 gap-0.5">
                      <Text class="text-sm font-medium text-card-foreground">{scopeNames[stat().scope]}</Text>
                      <Text class="text-xs text-muted-foreground">{usageText(stat())}</Text>
                    </View>
                    <Action label={stat().scope === "all" ? "清空历史" : "清理"}
                      testID={stat().scope === "all" ? "clear-history" : `clean-${stat().scope}`}
                      tone="danger" disabled={busy() || stat().count === 0} onPress={() => clean(stat().scope)} />
                  </View>
                )}
              </Each>
            </If>
          </View>
        </UsageSection>
        <View class="mx-4 h-px bg-border" />
        <UsageSection title="集合" icon="folder" id="storage-collections" usage={collections()}>
          <View class="px-4 pb-2 pl-7">
            <If when={collections()} else={
              <Action label="重新读取集合统计" onPress={() => void reload()} />
            }>
              {(storage) => (
                <Each of={storage().collections} key={(collection) => collection.id}>
                  {(collection) => (
                    <View class="min-h-11 flex-row items-center gap-3 border-t border-border">
                      <Text class="min-w-0 flex-1 text-sm text-card-foreground">{collection().name}</Text>
                      <Text class="text-xs text-muted-foreground">{usageText(collection())}</Text>
                    </View>
                  )}
                </Each>
              )}
            </If>
            <If when={collections()?.collections.length === 0}>
              <Text class="border-t border-border py-3 text-sm text-muted-foreground">暂无集合</Text>
            </If>
          </View>
        </UsageSection>
      </View>
      <View class="gap-3 rounded-2xl bg-card p-4">
        <Text role="header" class="text-lg font-semibold text-card-foreground">历史保留</Text>
        <If when={management() !== undefined}>
          <Text class="text-sm text-muted-foreground">留空表示不限。</Text>
          <Text class="text-sm font-medium text-card-foreground">最多保留条数</Text>
          <Input value={records()} onChange={({ value }) => records.set(value)} placeholder="不限"
            accessibilityLabel="最多保留条数" keyboardType="number-pad"
            class="min-h-11 rounded-xl border border-border px-3 text-card-foreground" />
          <Text class="text-sm font-medium text-card-foreground">最多保留天数</Text>
          <Input value={days()} onChange={({ value }) => days.set(value)} placeholder="不限"
            accessibilityLabel="最多保留天数" keyboardType="number-pad"
            class="min-h-11 rounded-xl border border-border px-3 text-card-foreground" />
          <Action label="保存保留规则" tone="primary" disabled={busy()} onPress={save} />
        </If>
      </View>
    </>
  );
}
