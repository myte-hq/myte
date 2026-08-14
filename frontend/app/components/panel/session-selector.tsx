import { Link } from "react-router";
import Panel from "~/components/container/panel";

type Session = {
  id: string;
  title: string;
};

type SessionSelectorProps = {
  sessions: Session[];
};

export default function SessionSelector({ sessions }: SessionSelectorProps) {
  return (
    <Panel title="Session Selector" className="flex-1 overflow-auto">
      <div className="flex flex-col gap-2">
        {sessions.map((session) => (
          <Link
            key={session.id}
            to={`/sessions/${session.id}`}
            className="flex flex-col p-2 rounded-md text-dim hover:bg-white/5 hover:text-white"
          >
            <span>{session.title}</span>
            <span className="text-xs">Go to Session</span>
          </Link>
        ))}
      </div>
    </Panel>
  );
}
