import Panel from "~/components/container/panel";

const dungeonMaster = [{ dmName: "John doe" }];

export default function DungeonMaster() {
  return (
    <Panel title="Dungeon Master" className="h-64">
      <span className="text-muted-foreground">{dungeonMaster[0].dmName}</span>
    </Panel>
  );
}
