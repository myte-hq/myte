import Panel from "~/components/container/panel";

// Hardcoded party members. Semi prep for party fetch.
const party = [
  { name: "Alice", player: "CoolUser123" },
  { name: "Bob", player: "BackstabbahxX" },
  { name: "Charlie", player: "LeetZor69" },
];

export default function Party() {
  return (
    <Panel title="Party" className="min-h-64">
      {party.map((member, index) => (
        <p key={index} className="text-muted-foreground">
          {member.name} - {member.player}
        </p>
      ))}
    </Panel>
  );
}
