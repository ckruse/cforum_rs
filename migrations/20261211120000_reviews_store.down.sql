DROP TRIGGER users__reviews_stale_update_trg ON public.users;
DROP TRIGGER users__reviews_stale_insert_delete_trg ON public.users;
DROP FUNCTION public.users_reviews_stale_trigger();

DROP TRIGGER badges_users__reviews_stale_update_trg ON public.badges_users;
DROP TRIGGER badges_users__reviews_stale_insert_delete_trg ON public.badges_users;
DROP FUNCTION public.badges_users_reviews_stale_trigger();

DROP TRIGGER scores__reviews_stale_trg ON public.scores;
DROP FUNCTION public.scores_reviews_stale_trigger();

DROP TRIGGER messages_tags__reviews_stale_trg ON public.messages_tags;
DROP FUNCTION public.messages_tags_reviews_stale_trigger();

DROP TRIGGER messages__reviews_stale_update_trg ON public.messages;
DROP TRIGGER messages__reviews_stale_insert_delete_trg ON public.messages;
DROP FUNCTION public.messages_reviews_stale_trigger();
DROP FUNCTION public.mark_message_reviews_stale(messages);
DROP FUNCTION public.mark_reviews_stale(BIGINT, TIMESTAMP WITHOUT TIME ZONE);
DROP FUNCTION public.review_year(TIMESTAMP WITHOUT TIME ZONE);

DROP TABLE user_reviews;
DROP TABLE forum_reviews;
