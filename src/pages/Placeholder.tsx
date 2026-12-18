export function Placeholder({ title, body }: { title: string; body: string }) {
  return (
    <div className="page">
      <h1 className="display">{title}</h1>
      <div className="empty" style={{ marginTop: 28 }}>{body}</div>
    </div>
  );
}
