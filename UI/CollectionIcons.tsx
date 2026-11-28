import { List, signal, Text, View, type JSX } from "nsh";
import { clipboard, CollectionIcon, hasNativeUI } from "./bridge";
import { SearchField } from "./components";

type SymbolOption = { icon: string; label: string };
type SymbolGroup = { title: string; options: readonly SymbolOption[] };

function symbols(entries: readonly (readonly [icon: string, label: string])[]): SymbolOption[] {
  return entries.map(([icon, label]) => ({ icon, label }));
}

export const iconPresets = [
  symbols([
    ["folder", "文件夹"], ["star", "星标"], ["briefcase", "工作"],
    ["airplane", "旅行"], ["heart", "爱心"],
  ]),
  symbols([
    ["book", "书本"], ["house", "家"], ["cart", "购物车"], ["bookmark", "书签"],
  ]),
];

const groups: SymbolGroup[] = [
  { title: "常用", options: iconPresets.flat() },
  { title: "文档与工作", options: symbols([
    ["doc", "文档"], ["doc.text", "文本"], ["doc.on.doc", "副本"], ["clipboard", "剪贴板"],
    ["archivebox", "归档"], ["tray", "收件箱"], ["note.text", "便签"], ["list.bullet", "清单"],
    ["checkmark.circle", "完成"], ["pencil", "铅笔"], ["paperclip", "附件"], ["calendar", "日历"],
    ["clock", "时钟"], ["alarm", "闹钟"], ["tag", "标签"], ["flag", "旗帜"],
    ["building.2", "办公楼"], ["chart.bar", "图表"], ["lightbulb", "灵感"], ["graduationcap", "学习"],
  ]) },
  { title: "生活与休闲", options: symbols([
    ["cup.and.saucer", "咖啡"], ["fork.knife", "餐饮"], ["bag", "手提袋"], ["gift", "礼物"],
    ["birthday.cake", "蛋糕"], ["balloon", "气球"], ["tshirt", "衣服"], ["bed.double", "睡眠"],
    ["medal", "奖牌"], ["gamecontroller", "游戏"], ["sportscourt", "运动场"], ["dumbbell", "健身"],
    ["pawprint", "宠物"], ["wrench.and.screwdriver", "工具"], ["scissors", "剪刀"], ["creditcard", "卡片"],
  ]) },
  { title: "地点与交通", options: symbols([
    ["map", "地图"], ["mappin.circle", "地址"], ["location", "位置"], ["globe", "世界"],
    ["car", "汽车"], ["bus", "公交车"], ["tram", "电车"], ["train.side.front.car", "火车"],
    ["ferry", "渡船"], ["bicycle", "自行车"], ["scooter", "滑板车"], ["tent", "露营"],
    ["backpack", "背包"], ["suitcase", "行李箱"], ["signpost.right", "路标"], ["fuelpump", "加油站"],
  ]) },
  { title: "人物与交流", options: symbols([
    ["person", "人物"], ["person.2", "两个人"], ["person.3", "群组"], ["hand.wave", "挥手"],
    ["hand.thumbsup", "赞"], ["face.smiling", "笑脸"], ["message", "消息"], ["bubble.left.and.bubble.right", "对话"],
    ["quote.bubble", "引用"], ["envelope", "信件"], ["phone", "电话"], ["bell", "铃铛"],
  ]) },
  { title: "媒体与设备", options: symbols([
    ["photo", "照片"], ["camera", "相机"], ["video", "录像"], ["film", "影片"],
    ["music.note", "音乐"], ["headphones", "耳机"], ["mic", "麦克风"], ["speaker.wave.2", "声音"],
    ["tv", "电视"], ["desktopcomputer", "电脑"], ["laptopcomputer", "笔记本电脑"], ["iphone", "手机"],
    ["printer", "打印机"], ["keyboard", "键盘"], ["link", "链接"], ["qrcode", "二维码"],
  ]) },
  { title: "自然与天气", options: symbols([
    ["sun.max", "太阳"], ["moon", "月亮"], ["cloud", "云"], ["cloud.rain", "下雨"],
    ["bolt", "闪电"], ["snowflake", "雪花"], ["umbrella", "雨伞"], ["wind", "风"],
    ["leaf", "叶子"], ["tree", "树"], ["mountain.2", "山"], ["water.waves", "水波"],
    ["drop", "水滴"], ["flame", "火焰"], ["moon.stars", "星空"], ["sparkles", "闪光"],
  ]) },
  { title: "形状与标记", options: symbols([
    ["circle", "圆形"], ["square", "正方形"], ["triangle", "三角形"], ["diamond", "菱形"],
    ["hexagon", "六边形"], ["seal", "印章"], ["lock", "锁"], ["key", "钥匙"],
    ["shield", "盾牌"], ["pin", "图钉"], ["star.circle", "圆形星标"], ["heart.circle", "圆形爱心"],
  ]) },
];

const knownSymbols = new Set(groups.flatMap(({ options }) => options.map(({ icon }) => icon)));
const systemSymbols = signal<Set<string>>();

export function isListedCollectionIcon(icon: string): boolean {
  return knownSymbols.has(icon) || systemSymbols()?.has(icon) === true;
}

export function CollectionIconOption(props: {
  icon: string;
  label: string;
  selected?: boolean;
  expandable?: boolean;
  onPress: () => void;
}): JSX.Element {
  return (
    <View
      role="button"
      testID={props.expandable ? "collections-more-icons" : undefined}
      accessibilityLabel={props.label}
      accessibilityState={{ selected: props.selected }}
      class={`h-12 flex-1 items-center justify-center rounded-xl active:bg-accent ${props.expandable ? "border border-border bg-muted" : props.selected ? "bg-accent" : "bg-card"}`}
      onPress={props.onPress}
    >
      <CollectionIcon icon={props.icon} tint={props.selected || props.expandable ? "blue" : "label"} class="h-5 w-5" />
    </View>
  );
}

function rows(options: readonly SymbolOption[]): SymbolOption[][] {
  const groups: SymbolOption[][] = [];
  for (let index = 0; index < options.length; index += 5) {
    groups.push(options.slice(index, index + 5));
  }
  return groups;
}

type BrowserRow = { id: string; heading?: string; options?: readonly SymbolOption[] };

export function CollectionIconBrowser(props: { selected: string; onChoose: (icon: string) => void }): JSX.Element {
  const query = signal("");
  if (hasNativeUI && !systemSymbols()) {
    void clipboard.collectionSymbols().then(({ names }) => systemSymbols.set(new Set(names))).catch(() => {
      // The curated choices are still available if the full catalog cannot be loaded.
    });
  }

  const visibleRows = (): BrowserRow[] => {
    const keyword = query().trim().toLowerCase();
    const matches = groups.map(({ title, options }) => ({
      title,
      options: !keyword || title.includes(keyword) ? options
        : options.filter(({ icon, label }) => icon.includes(keyword) || label.includes(keyword)),
    }));
    const other = Array.from(systemSymbols() ?? []).filter((icon) => !knownSymbols.has(icon) && icon.includes(keyword));
    if (other.length) matches.push({
      title: "所有系统图标",
      options: other.map((icon) => ({ icon, label: icon })),
    });
    return matches.flatMap(({ title, options }) => options.length ? [
      { id: title, heading: title },
      ...rows(options).map((row) => ({ id: `${title}-${row[0].icon}`, options: row })),
    ] : []);
  };

  return (
    <>
      <View class="px-5 pb-3">
        <SearchField label="搜索图标" testID="collection-icon-search" value={query()} onChange={(value) => query.set(value)} />
      </View>
      <List each={visibleRows()} keyExtractor={({ id }) => id} estimatedItemSize={56}
        class="flex-1" contentClass="px-5 pb-24" keyboardDismissMode="on-drag" keyboardShouldPersistTaps="handled"
        empty={() => <Text class="pt-8 text-center text-muted-foreground">没有匹配的图标</Text>}>
        {(row) => (
          <If when={row().options} else={
            <Text role="header" class="pb-2 pt-4 font-semibold text-foreground">{row().heading}</Text>
          }>
            {(options) => (
              <View class="mb-2 flex-row gap-2">
                <Each of={options()} key={({ icon }) => icon}>
                  {(option) => (
                    <CollectionIconOption icon={option().icon} label={option().label}
                      selected={props.selected === option().icon} onPress={() => props.onChoose(option().icon)} />
                  )}
                </Each>
                <Each of={Array.from({ length: 5 - options().length }, (_, index) => index)}>
                  {() => <View class="flex-1" />}
                </Each>
              </View>
            )}
          </If>
        )}
      </List>
    </>
  );
}
