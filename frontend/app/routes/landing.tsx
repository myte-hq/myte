import { Link } from "react-router";

export default function LandingPage() {
  const sessionId = "d107a096-3697-49d1-9387-a107937990fa";

  return (
    <div>
      <h1>Welcome to the Myte Prototype</h1>
      <p>This is the landing page for the Myte application.</p>

      <Link to={`/sessions/${sessionId}`}>
        <button className="bg-blue-500 text-white px-4 py-2 rounded">
          Open currentSession
        </button>
      </Link>
    </div>
  );
}
