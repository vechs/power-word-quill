-- Compare the incremental trigger with a full projection after every operation.
BEGIN;
DO $$
DECLARE
    w uuid := gen_random_uuid();
    c uuid := gen_random_uuid();
    s uuid := gen_random_uuid();
    initial jsonb;
    edited jsonb;
    spliced jsonb;
    snapshot jsonb;
    withdrawn boolean;
    untouched tid;
    step integer := 0;
BEGIN
    INSERT INTO workspaces(id,name) VALUES (w,'Search fixture');
    INSERT INTO campaigns(workspace_id,id,name) VALUES (w,c,'Search fixture');
    SELECT jsonb_agg(jsonb_build_object('id',gen_random_uuid(),'speaker','Quill',
        'text','synthetic line '||n,'time',n,'source','Discord',
        'notes',jsonb_build_array(jsonb_build_object('text','Private', 'colour',2))) ORDER BY n)
        INTO initial FROM generate_series(1,512) n;
    edited := jsonb_set(initial,'{0,notes,0,text}','"Revised private note"');
    edited := jsonb_set(edited,'{299,time}','300.00');
    edited := jsonb_set(edited,'{300,text}','"Changed passage"');
    edited := jsonb_set(edited,'{301,source}','"Microphone"');
    edited := jsonb_set(edited,'{302,notes,0,colour}','4');
    spliced := jsonb_insert(edited - 2,'{8}',edited->2);

    FOR snapshot,withdrawn IN VALUES
        (initial,false), (edited,false), (spliced,false),
        (spliced - 0,false), (spliced,false), (initial,true),
        (edited,true), (edited,false), ('[]'::jsonb,false),
        (initial,false), (NULL::jsonb,false), (edited,false)
    LOOP
        step := step + 1;
        INSERT INTO sessions(workspace_id,campaign_id,id,version,body,deleted)
            VALUES (w,c,s,step,CASE WHEN snapshot IS NULL THEN '{}'::jsonb
                ELSE jsonb_build_object('lines',snapshot) END,withdrawn)
            ON CONFLICT (workspace_id,campaign_id,id) DO UPDATE
            SET version=excluded.version,body=excluded.body,deleted=excluded.deleted;
        IF EXISTS (
            SELECT FROM pwq_project_lines(CASE WHEN NOT withdrawn THEN snapshot END) expected
            FULL JOIN (SELECT ordinal,entry FROM transcript_search
                WHERE (workspace_id,campaign_id,session_id)=(w,c,s)) actual USING(ordinal)
            WHERE actual.entry IS DISTINCT FROM expected.entry
        ) THEN
            RAISE EXCEPTION 'Incremental search differed at step %', step;
        END IF;
        IF step = 1 THEN
            SELECT ctid INTO STRICT untouched FROM transcript_search
                WHERE (workspace_id,campaign_id,session_id,ordinal)=(w,c,s,1);
        ELSIF step = 2 AND NOT EXISTS (SELECT FROM transcript_search WHERE ctid=untouched) THEN
            RAISE EXCEPTION 'Private note text caused an unnecessary index rewrite';
        END IF;
    END LOOP;
    DELETE FROM sessions WHERE (workspace_id,campaign_id,id)=(w,c,s);
    IF EXISTS (SELECT FROM transcript_search WHERE (workspace_id,campaign_id,session_id)=(w,c,s)) THEN
        RAISE EXCEPTION 'Search entries survived session removal';
    END IF;
END
$$;
ROLLBACK;
