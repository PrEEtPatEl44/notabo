import { useEffect, useState } from "react";
import { consent, onConsent, type ConsentPost } from "../lib/detect";

/** "Posted in Zoom chat", or why not, with Copy message to paste it yourself. */
export function ConsentNotice({ meetingId }: { meetingId: string }) {
  const [post, setPost] = useState<ConsentPost | null>(null);
  const [hidden, setHidden] = useState(false);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    let alive = true;
    consent.status(meetingId).then((p) => alive && p && setPost(p), () => {});
    const unlisten = onConsent((p) => {
      if (p.meeting_id !== meetingId) return;
      setPost(p);
      setHidden(false);
    });
    return () => {
      alive = false;
      void unlisten.then((f) => f());
    };
  }, [meetingId]);

  if (!post || hidden) return null;
  const dismiss = (
    <button className="linkbtn" onClick={() => setHidden(true)}>
      Dismiss
    </button>
  );
  if (post.posted) {
    return (
      <div className="note__alert note__consent" role="status">
        <span>Posted in {post.app} chat: “{post.message}”</span>
        {dismiss}
      </div>
    );
  }
  return (
    <div className="note__alert note__consent" role="alert">
      <span>
        Couldn’t post the transcription message in {post.app} chat. {post.reason}
        {post.needs_permission &&
          " Allow Porridge in System Settings › Privacy & Security › Accessibility."}
      </span>
      <button
        className="btn btn--soft"
        onClick={() =>
          navigator.clipboard.writeText(post.message).then(() => setCopied(true), () => {})
        }
      >
        {copied ? "Copied" : "Copy message"}
      </button>
      {dismiss}
    </div>
  );
}
