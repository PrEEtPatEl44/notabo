-- A chat turn can be a recipe run: content holds the expanded prompt (what the
-- model saw, replayed as history), label what the user sees ("/action-items").
ALTER TABLE chat_messages ADD COLUMN label TEXT;
