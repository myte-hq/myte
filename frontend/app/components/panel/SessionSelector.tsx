import { Link, useNavigate } from "react-router";
import { useState } from "react";
import { FiCheck } from "react-icons/fi";
import Panel from "~/components/container/panel";
import ControlButton from "../button/control";
import { supabase } from "~/library/supabase";

type Session = {
  id: string;
  title: string;
};

type SessionSelectorProps = {
  sessions: Session[];
};

export default function SessionSelector({ sessions }: SessionSelectorProps) {
  const navigate = useNavigate();
  const [creating, setCreating] = useState(false);
  const [sessionTitle, setSessionTitle] = useState("");

  function handleClick() {
    setCreating((current) => {
      if (current) {
        setSessionTitle("");
      }

      return !current;
    });
  }

  function handleTitleChange(event: React.ChangeEvent<HTMLInputElement>) {
    setSessionTitle(event.target.value);
  }

  async function createSession() {
    try {
    const base = import.meta.env.VITE_API_BASE || "";

    const {
      data: { session: authSession },
    } = await supabase.auth.getSession();

    if (!authSession?.access_token) {
      throw new Response("Unauthorized", { status: 401 });
    }

      const response = await fetch(`${base}/sessions`, {
        method: "POST",
        headers: { 
          "Content-Type": "application/json",
          Authorization: `Bearer ${authSession.access_token}`,
        },
        body: JSON.stringify({ title: sessionTitle }),
      });

      if (!response.ok) {
        throw new Error(`Failed to create session: ${response.status}`);
      }

      const body = await response.json();
      const createdSession = body.result?.session;

      if (createdSession?.id) {
        setSessionTitle("");
        setCreating(false);
        navigate(`/sessions/${createdSession.id}`);
      }
    } catch (error) {
      console.error("Could not create session:", error);
    }
  }

  return (
    <Panel
      title="Session Selector"
      action={
        <ControlButton onClick={handleClick}>
          {creating ? "-" : "+"}
        </ControlButton>
      }
      className="flex flex-1 flex-col overflow-hidden">
      {creating ?
        <div className="mt-2 flex items-center gap-2">
          <input
            id="sessionTitle"
            value={sessionTitle}
            onChange={handleTitleChange}
            placeholder="Name your session"
            className="min-w-0 flex-1"
          />
          <button
            type="button"
            onClick={createSession}
            className="ml-auto flex h-12 w-12 shrink-0 cursor-pointer items-center justify-center"
          >
            <FiCheck className="mx-auto" />
          </button>
        </div>
        : null}
      <div className="min-h-0 flex-1 overflow-auto mt-2">
        <div className="flex flex-col gap-2">
          {sessions.map((session) => (
            <Link
              key={session.id}
              to={`/sessions/${session.id}`}
              className="flex flex-col p-2 rounded-md text-muted-foreground hover:bg-white/5 hover:text-white"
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
