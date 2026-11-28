import { cleanup, host, signal, Text, View, type JSX } from "nsh";
import { Collapsible, Input, Menu, MenuItem, Sheet } from "nsh/base";
import {
  clipboard, CollectionIcon, errorStatus, hasNativeUI, NativeMenuButton,
  type HistoryRetention, type HistoryScope, type MenuChoice, type Status,
} from "./bridge";
import { CloudStorage } from "./CloudStorage";
import { Action, confirmDelete, SettingsCard } from "./components";

const scopeNames: Record<HistoryScope, string> = {
  all: "全部",
  day: "一天以前",
  week: "一周以前",
  month: "一个月以前",
  year: "一年以前",
};

const rules = {
  maxRecords: { title: "最多保留条数", unit: "条", presets: [50, 100, 250, 500, 1_000] },
  maxDays: { title: "最多保留天数", unit: "天", presets: [1, 7, 30, 90, 365] },
};
type Rule = keyof typeof rules;
type Usage = { count: number; bytes: number };

const number = new Intl.NumberFormat("zh-CN", { maximumFractionDigits: 1 });

function usageText(usage: Usage | undefined): string {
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

function UsageSection(props: { title: string; id: string; usage?: Usage; children: JSX.Element }): JSX.Element {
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
        <Text class="min-w-0 flex-1 font-medium text-card-foreground">{props.title}</Text>
        <Text class="text-sm text-muted-foreground">{usageText(props.usage)}</Text>
        <CollectionIcon icon={expanded() ? "chevron.down" : "chevron.right"} tint="secondary" class="h-3 w-3" />
      </View>
    </Collapsible>
  );
}

function UsageRow(props: {
  title: string;
  usage: Usage;
  action: string;
  id: string;
  disabled: boolean;
  onClear: () => void;
}): JSX.Element {
  return (
    <View class="min-h-12 flex-row items-center gap-2 border-t border-border">
      <View class="min-w-0 flex-1 gap-0.5 py-2">
        <Text class="text-sm font-medium text-card-foreground">{props.title}</Text>
        <Text class="text-xs text-muted-foreground">{usageText(props.usage)}</Text>
      </View>
      <View role="button" accessibilityLabel={props.action} testID={props.id}
        disabled={props.disabled || props.usage.count === 0}
        class="min-h-11 min-w-11 items-center justify-center px-2 active:opacity-60 disabled:opacity-45"
        onPress={props.onClear}>
        <Text class="text-sm font-semibold text-destructive">{props.action}</Text>
      </View>
    </View>
  );
}

function RetentionRow(props: {
  rule: Rule;
  value?: number;
  disabled: boolean;
  onSelect: (id: string) => void;
}): JSX.Element {
  const spec = rules[props.rule];
  const format = (value: number) => `${number.format(value)} ${spec.unit}`;
  const selected = () => props.value === undefined ? "unlimited"
    : spec.presets.includes(props.value) ? String(props.value) : "custom";
  const title = () => props.value === undefined ? "不限" : format(props.value);
  const options = (): MenuChoice[] => [
    { id: "unlimited", label: "不限" },
    ...spec.presets.map((value) => ({ id: String(value), label: format(value) })),
    { id: "custom", label: "自定义…", icon: "pencil" },
  ].map((item) => ({ ...item, selected: item.id === selected() }));
  return (
    <View class="min-h-12 flex-row items-center gap-2 px-4">
      <Text class="min-w-0 flex-1 text-base text-card-foreground">{spec.title}</Text>
      <If when={hasNativeUI} else={
        <Menu popupClass="rounded-t-3xl bg-card p-4"
          trigger={
            <View role="button" accessibilityLabel={spec.title} disabled={props.disabled}
              testID={`retention-${props.rule}`} class="min-h-11 flex-row items-center gap-2 px-2">
              <Text class="text-base text-muted-foreground">{title()}</Text>
              <CollectionIcon icon="chevron.up.chevron.down" tint="secondary" class="h-3 w-3" />
            </View>
          }>
          <Each of={options()}>
            {(item) => (
              <MenuItem onSelect={() => props.onSelect(item().id)} checked={item().selected}
                class="min-h-11 justify-center px-3">
                <Text class="text-base text-foreground">{item().label}</Text>
              </MenuItem>
            )}
          </Each>
        </Menu>
      }>
        <NativeMenuButton icon="chevron.up.chevron.down" label={spec.title} title={title()}
          items={options()} class="h-11 w-[116px] shrink-0" disabled={props.disabled}
          onSelect={({ id }) => props.onSelect(id)} />
      </If>
    </View>
  );
}

export function HistoryMaintenance(props: { onStatus?: (status: Status) => void }): JSX.Element {
  const management = signal<Awaited<ReturnType<typeof clipboard.historyManagement>>>();
  const collectionStats = signal<Awaited<ReturnType<typeof clipboard.collectionStorage>>>();
  const custom = signal<Rule>();
  const customValue = signal("");
  const busy = signal(false);
  let request = 0;

  async function reload() {
    const current = ++request;
    const [history, collectionStorage] = await Promise.allSettled([
      clipboard.historyManagement(),
      clipboard.collectionStorage(),
    ]);
    if (current !== request) return;

    if (history.status === "fulfilled") management.set(history.value);
    if (collectionStorage.status === "fulfilled") collectionStats.set(collectionStorage.value);
    if (history.status === "rejected") props.onStatus?.(errorStatus(history.reason));
    else if (collectionStorage.status === "rejected") props.onStatus?.(errorStatus(collectionStorage.reason));
  }

  void reload();
  cleanup(host.on("history.changed", () => {
    if (!busy()) void reload();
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

  function apply(rule: Rule, value?: number) {
    void run(async () => {
      const retention = management()?.retention;
      if (!retention || value === retention[rule]) return;
      const reduces = value !== undefined && value < (retention[rule] ?? Infinity);
      if (reduces && !await confirmDelete("应用保留规则？", "超出新上限的历史会立即删除。")) return;
      const updated: HistoryRetention = { ...retention, [rule]: value };
      await clipboard.setRetention(updated);
      await reload();
      props.onStatus?.({ level: "info", message: "保留规则已保存。" });
    });
  }

  function choose(rule: Rule, id: string) {
    if (id === "custom") {
      customValue.set(management()?.retention[rule]?.toString() ?? "");
      custom.set(rule);
    } else {
      apply(rule, id === "unlimited" ? undefined : Number(id));
    }
  }

  const validatedNumber = () => {
    const value = customValue().trim();
    const parsed = Number(value);
    return /^\d+$/.test(value) && Number.isSafeInteger(parsed) && parsed > 0 ? parsed : undefined;
  };

  function saveCustom() {
    const rule = custom();
    const value = validatedNumber();
    if (rule && value !== undefined) {
      custom.set(undefined);
      apply(rule, value);
    }
  }

  function cleanHistory(scope: HistoryScope) {
    void run(async () => {
      const all = scope === "all";
      const title = all ? "清空历史？" : `清理「${scopeNames[scope]}」的历史？`;
      if (!await confirmDelete(title, "删除的历史无法恢复。集合内容会保留。")) return;
      if (all) await clipboard.clear();
      else await clipboard.cleanHistory(scope);
      await reload();
      props.onStatus?.({ level: "info", message: all ? "历史已清空。" : "已清理所选范围。" });
    });
  }

  function clearCollection(id: string, name: string) {
    void run(async () => {
      const title = id === "all" ? "清空所有集合内容？" : `清空「${name}」？`;
      if (!await confirmDelete(title, "集合及其图标会保留。删除的内容无法恢复。")) return;
      await clipboard.clearCollection(id);
      await reload();
      props.onStatus?.({ level: "info", message: id === "all" ? "已清空所有集合内容。" : `「${name}」已清空。` });
    });
  }

  return (
    <>
      <SettingsCard title="历史保留">
        <RetentionRow rule="maxRecords" value={management()?.retention.maxRecords}
          disabled={busy() || !management()} onSelect={(id) => choose("maxRecords", id)} />
        <View class="mx-4 h-px bg-border" />
        <RetentionRow rule="maxDays" value={management()?.retention.maxDays}
          disabled={busy() || !management()} onSelect={(id) => choose("maxDays", id)} />
      </SettingsCard>
      <SettingsCard title="存储">
        <CloudStorage onStatus={props.onStatus} />
        <View class="mx-4 h-px bg-border" />
        <UsageSection title="历史" id="storage-history" usage={management()?.stats.find(({ scope }) => scope === "all")}>
          <View class="px-4 pb-2">
            <If when={management()} else={<Action label="重新读取历史统计" onPress={() => void reload()} />}>
              {(history) => (
                <Each of={history().stats} key={(stat) => stat.scope}>
                  {(stat) => (
                    <UsageRow title={scopeNames[stat().scope]} usage={stat()} disabled={busy()}
                      action={stat().scope === "all" ? "清空历史" : "清理"}
                      id={stat().scope === "all" ? "clear-history" : `clean-${stat().scope}`}
                      onClear={() => cleanHistory(stat().scope)} />
                  )}
                </Each>
              )}
            </If>
          </View>
        </UsageSection>
        <View class="mx-4 h-px bg-border" />
        <UsageSection title="集合" id="storage-collections" usage={collectionStats()}>
          <View class="px-4 pb-2">
            <If when={collectionStats()} else={<Action label="重新读取集合统计" onPress={() => void reload()} />}>
              {(storage) => (
                <>
                  <UsageRow title="全部" usage={storage()} action="清空全部" id="clear-collections" disabled={busy()}
                    onClear={() => clearCollection("all", "全部")} />
                  <Each of={storage().collections} key={(collection) => collection.id}>
                    {(collection) => (
                      <UsageRow title={collection().name} usage={collection()} action="清空" id={`clear-collection-${collection().id}`}
                        disabled={busy()} onClear={() => clearCollection(collection().id, collection().name)} />
                    )}
                  </Each>
                </>
              )}
            </If>
          </View>
        </UsageSection>
      </SettingsCard>
      <Sheet open={custom() !== undefined} onOpenChange={({ open }) => { if (!open) custom.set(undefined); }}
        closeOnSwipe popupClass="rounded-t-3xl bg-card p-5" backdropClass="bg-black/30">
        <If when={custom()}>
          {(rule) => (
            <View class="gap-4">
              <Text role="header" class="text-xl font-semibold text-foreground">{rules[rule()].title}</Text>
              <Input value={customValue()} onChange={({ value }) => customValue.set(value)}
                keyboardType="number-pad" accessibilityLabel="自定义保留值" placeholder="输入正整数"
                class="min-h-12 rounded-xl bg-muted px-4 text-base text-foreground" />
              <View class="flex-row justify-end gap-2">
                <Action label="取消" onPress={() => custom.set(undefined)} />
                <Action label="应用" tone="primary" disabled={validatedNumber() === undefined} onPress={saveCustom} />
              </View>
            </View>
          )}
        </If>
      </Sheet>
    </>
  );
}
