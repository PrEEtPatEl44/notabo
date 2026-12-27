-- Who named a note: 'user', 'calendar' or 'ai'; empty while it has the name it
-- was made with. Only the user's own names are never replaced, so older names
-- count as theirs unless they're ones the app gives.
ALTER TABLE meetings ADD COLUMN title_from TEXT;
UPDATE meetings SET title_from = 'user'
WHERE trim(title) NOT IN ('', 'New note', 'Call', 'Meeting call', 'Zoom call', 'Google Meet call');
