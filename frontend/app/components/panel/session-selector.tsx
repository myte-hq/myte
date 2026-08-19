import { Link, useNavigate } from "react-router";
import Panel from "~/components/container/panel";
import ControlButton from "../button/control";

type Session = {
  id: string;
  title: string;
};

type SessionSelectorProps = {
  sessions: Session[];
};

export default function SessionSelector({ sessions }: SessionSelectorProps) {
  const navigate = useNavigate();

  async function createSession() {
    try {
      const base = import.meta.env.VITE_API_BASE || "";

      const response = await fetch(`${base}/sessions`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ title: "New Session" }),
      });

      if (!response.ok) {
        throw new Error(`Failed to create session: ${response.status}`);
      }

      const body = await response.json();
      const session = body.session?.[0];

      if (session?.id) {
        navigate(`/sessions/${session.id}`);
      }
    } catch (error) {
      console.error("Could not create session:", error);
    }
  }

  return (
    <Panel 
      title="Session Selector" 
      action={<ControlButton onClick={createSession} >+</ControlButton>}
      className="flex flex-1 flex-col overflow-hidden">
      <div className="min-h-0 flex-1 overflow-auto mt-2">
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
      </div>
    </Panel>
  );
}
