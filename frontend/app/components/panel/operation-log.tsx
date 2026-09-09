import Panel from "~/components/container/panel";

const operationLog = [
  {
    action: "Create Region",
    description: "Far far away",
    success: "Region created",
  },
  {
    action: "Create location",
    description: "In the middle of nowhere",
    success: "Location created",
  },
];

export default function OperationLog() {
  return (
    <Panel title="Operation Log" className="flex-1">
      {operationLog.map((entry, index) => (
        <p key={index} className="text-muted-foreground">
          {entry.action}: {entry.description}
        </p>
      ))}
    </Panel>
  );
}
