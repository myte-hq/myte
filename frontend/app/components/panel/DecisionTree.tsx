import Panel from "~/components/container/Panel";

const decisionTree = [{ description: "Group went south" }];

export default function DecisionTree() {
  return (
    <Panel title="Decision Tree" className="flex-1">
      {decisionTree.map((entry, index) => (
        <div className="flex flex-col p-2 rounded-md" key={index}>
          <p key={index} className="text-muted-foreground">
            {entry.description}
            <button className="p-1 rounded-md text-white">Go back?</button>
          </p>
        </div>
      ))}
    </Panel>
  );
}
